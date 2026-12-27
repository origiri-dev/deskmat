//! Linux system telemetry services (Battery, CPU, Memory).

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::sync::mpsc;

use deskmat_core::events::{ShellEvent, Telemetry};
use deskmat_core::models::{BatteryState, BatteryStatus, CpuStatus, MemoryStatus};

/// Report the machine's state every `every` for as long as anyone listens.
pub async fn run(events: mpsc::Sender<ShellEvent>, every: Duration) {
    let mut timer = tokio::time::interval(every);
    let mut cpu = CpuMeter::default();
    loop {
        timer.tick().await;
        let telemetry = Telemetry {
            battery: read_battery_status().ok(),
            cpu: cpu.read().ok(),
            memory: read_memory_status().ok(),
        };
        if events.send(ShellEvent::Telemetry(telemetry)).await.is_err() {
            return;
        }
    }
}

/// Read battery status from `/sys/class/power_supply/BAT*`.
pub fn read_battery_status() -> Result<BatteryStatus> {
    let power_supply = Path::new("/sys/class/power_supply");
    if !power_supply.exists() {
        anyhow::bail!("No power supply directory");
    }

    // Look for BAT0 or BAT1
    for entry in fs::read_dir(power_supply)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with("BAT") {
            let capacity_path = entry.path().join("capacity");
            let status_path = entry.path().join("status");

            if capacity_path.exists() {
                let capacity: f32 = fs::read_to_string(&capacity_path)?
                    .trim()
                    .parse()
                    .unwrap_or(100.0);
                let status_str = fs::read_to_string(&status_path)
                    .unwrap_or_default()
                    .trim()
                    .to_string();

                let state = match status_str.as_str() {
                    "Charging" => BatteryState::Charging,
                    "Discharging" => BatteryState::Discharging,
                    "Full" => BatteryState::Full,
                    "Not charging" => BatteryState::NotCharging,
                    _ => BatteryState::Unknown,
                };

                return Ok(BatteryStatus {
                    percentage: capacity,
                    state,
                    time_to_empty_secs: None,
                    time_to_full_secs: None,
                });
            }
        }
    }

    anyhow::bail!("No battery device found")
}

/// Read memory info from `/proc/meminfo`.
pub fn read_memory_status() -> Result<MemoryStatus> {
    let meminfo = fs::read_to_string("/proc/meminfo")?;
    let mut total_kb = 0u64;
    let mut available_kb = 0u64;

    for line in meminfo.lines() {
        if line.starts_with("MemTotal:") {
            total_kb = parse_meminfo_kb(line);
        } else if line.starts_with("MemAvailable:") {
            available_kb = parse_meminfo_kb(line);
        }
    }

    if total_kb == 0 {
        anyhow::bail!("Invalid MemTotal in /proc/meminfo");
    }

    let total_bytes = total_kb * 1024;
    let available_bytes = available_kb * 1024;
    let used_bytes = total_bytes.saturating_sub(available_bytes);
    let usage_percentage = (used_bytes as f32 / total_bytes as f32) * 100.0;

    Ok(MemoryStatus {
        total_bytes,
        used_bytes,
        available_bytes,
        usage_percentage,
    })
}

fn parse_meminfo_kb(line: &str) -> u64 {
    line.split_whitespace()
        .nth(1)
        .and_then(|val| val.parse::<u64>().ok())
        .unwrap_or(0)
}

/// Measures how busy the CPU was since the last reading.
#[derive(Debug, Default)]
struct CpuMeter {
    last: CpuTimes,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CpuTimes {
    idle: u64,
    total: u64,
}

impl CpuMeter {
    fn read(&mut self) -> Result<CpuStatus> {
        let stat = fs::read_to_string("/proc/stat")?;
        let now = parse_cpu_times(&stat).context("Could not parse /proc/stat")?;
        Ok(CpuStatus {
            total_usage_percentage: self.advance(now),
            per_core_usage: vec![],
            temperature_celsius: None,
        })
    }

    fn advance(&mut self, now: CpuTimes) -> f32 {
        let total = now.total.saturating_sub(self.last.total);
        let idle = now.idle.saturating_sub(self.last.idle);
        self.last = now;
        if total == 0 {
            return 0.0;
        }
        total.saturating_sub(idle) as f32 / total as f32 * 100.0
    }
}

fn parse_cpu_times(stat: &str) -> Option<CpuTimes> {
    let times: Vec<u64> = stat
        .lines()
        .next()?
        .strip_prefix("cpu ")?
        .split_whitespace()
        // The guest times after the eighth are already part of user and nice.
        .take(8)
        .filter_map(|time| time.parse().ok())
        .collect();
    // Waiting for a disk is idle too.
    let idle = times.get(3)? + times.get(4).copied().unwrap_or(0);
    Some(CpuTimes {
        idle,
        total: times.iter().sum(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_meminfo_kb() {
        let line = "MemTotal:       32658428 kB";
        assert_eq!(parse_meminfo_kb(line), 32658428);
    }

    #[test]
    fn cpu_use_is_measured_between_readings() {
        let mut meter = CpuMeter::default();
        let first = parse_cpu_times("cpu  50 0 50 800 100 0 0 0 9 9\ncpu0 1 1 1 1\n").unwrap();
        assert_eq!(
            first,
            CpuTimes {
                idle: 900,
                total: 1000
            }
        );
        meter.advance(first);
        let busy = CpuTimes {
            idle: 925,
            total: 1100,
        };
        assert_eq!(meter.advance(busy), 75.0);
        assert_eq!(meter.advance(busy), 0.0);
    }
}
