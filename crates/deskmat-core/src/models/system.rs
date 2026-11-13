//! System telemetry and status models.

use serde::{Deserialize, Serialize};

/// Battery charging state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BatteryState {
    Charging,
    Discharging,
    Full,
    NotCharging,
    Unknown,
}

/// Battery status report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatteryStatus {
    pub percentage: f32,
    pub state: BatteryState,
    pub time_to_empty_secs: Option<u64>,
    pub time_to_full_secs: Option<u64>,
}

/// CPU usage report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpuStatus {
    pub total_usage_percentage: f32,
    pub per_core_usage: Vec<f32>,
    pub temperature_celsius: Option<f32>,
}

/// Memory consumption report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryStatus {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub usage_percentage: f32,
}

/// Audio volume and mute status.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioStatus {
    pub volume: f32,
    pub is_muted: bool,
    pub device_name: String,
}

/// Network connectivity state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetworkState {
    ConnectedEthernet,
    ConnectedWifi { ssid: String, strength_percent: u8 },
    Connecting,
    Disconnected,
}
