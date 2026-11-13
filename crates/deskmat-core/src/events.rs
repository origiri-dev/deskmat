//! Event definitions for the `deskmat` event bus.

use crate::models::{
    AudioStatus, BatteryStatus, CpuStatus, MemoryStatus, MprisPlayer, Notification,
    WindowInfo, Workspace,
};

/// High-level events emitted across `deskmat` subsystems.
#[derive(Debug, Clone, PartialEq)]
pub enum ShellEvent {
    // Hyprland IPC events
    WorkspaceChanged { active_id: i32, workspaces: Vec<Workspace> },
    ActiveWindowChanged(Option<WindowInfo>),
    MonitorLayoutChanged,

    // System Telemetry events
    BatteryUpdated(BatteryStatus),
    CpuUpdated(CpuStatus),
    MemoryUpdated(MemoryStatus),
    AudioUpdated(AudioStatus),

    // Notifications
    NotificationReceived(Notification),
    NotificationDismissed(u32),

    // Media
    MprisUpdated(MprisPlayer),
    MprisPlayerClosed(String),

    // User / UI Actions
    ToggleLauncher,
    ToggleControlCenter,
    ReloadConfig,
}
