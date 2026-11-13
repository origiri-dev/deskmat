//! Workspace and window models for Hyprland integration.

use serde::{Deserialize, Serialize};

/// Identifies a display monitor.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MonitorId(pub String);

/// Display monitor description and geometry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub id: MonitorId,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_rate: f32,
    pub scale: f32,
    pub is_focused: bool,
}

/// Workspace state in Hyprland.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: i32,
    pub name: String,
    pub monitor: String,
    pub windows_count: u32,
    pub is_active: bool,
    pub is_urgent: bool,
}

impl Workspace {
    pub fn new(id: i32, name: impl Into<String>, monitor: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            monitor: monitor.into(),
            windows_count: 0,
            is_active: false,
            is_urgent: false,
        }
    }
}

/// Information about a toplevel window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub address: String,
    pub title: String,
    pub class: String,
    pub workspace_id: i32,
    pub is_fullscreen: bool,
    pub is_floating: bool,
}
