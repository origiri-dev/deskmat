//! Linux system telemetry services (Battery, CPU, Memory).

use std::fs;
use std::path::Path;
use std::time::Duration;
use anyhow::Result;
use tokio::sync::mpsc;

use deskmat_core::events::ShellEvent;
use deskmat_core::models::{BatteryState, BatteryStatus, CpuStatus, MemoryStatus};

/// Telemetry polling service.
pub struct SystemMonitorService {
    interval: Duration,
}

impl SystemMonitorService {
    pub fn new(interval: Duration) -> Self {
        Self { interval }
    }

    /// Run the polling loop and send system events.
    pub async fn run(&self, tx: mpsc::Sender<ShellEvent>) -> Result<()> {
        let mut interval_timer = tokio::time::interval(self.interval);
        loop {
            interval_timer.tick().await;

            if let Ok(battery) = read_battery_status() {
                let _ = tx.send(ShellEvent::BatteryUpdated(battery)).await;
            }

            if let Ok(memory) = read_memory_status() {
                let _ = tx.send(ShellEvent::MemoryUpdated(memory)).await;
            }

            if let Ok(cpu) = read_cpu_status() {
                let _ = tx.send(ShellEvent::CpuUpdated(cpu)).await;
            }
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

/// Read CPU status from `/proc/stat`.
pub fn read_cpu_status() -> Result<CpuStatus> {
    let stat = fs::read_to_string("/proc/stat")?;
    for line in stat.lines() {
        if line.starts_with("cpu ") {
            let parts: Vec<u64> = line
                .split_whitespace()
                .skip(1)
                .filter_map(|s| s.parse().ok())
                .collect();
            if parts.len() >= 4 {
                let idle = parts[3];
                let total: u64 = parts.iter().sum();
                let usage = if total > 0 {
                    ((total - idle) as f32 / total as f32) * 100.0
                } else {
                    0.0
                };
                return Ok(CpuStatus {
                    total_usage_percentage: usage,
                    per_core_usage: vec![],
                    temperature_celsius: None,
                });
            }
        }
    }
    anyhow::bail!("Could not parse CPU stats from /proc/stat")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_meminfo_kb() {
        let line = "MemTotal:       32658428 kB";
        assert_eq!(parse_meminfo_kb(line), 32658428);
    }
}
