//! What the services tell the shell.

use crate::models::{
    AppWindow, Audio, BatteryStatus, CpuStatus, MemoryStatus, Notification, Player, TrayItem,
    TrayMenu, Workspace,
};

/// An event from a service, handled on the UI thread.
#[derive(Debug, Clone, PartialEq)]
pub enum ShellEvent {
    WorkspacesChanged(Vec<Workspace>),
    /// Those that opened first come first.
    WindowsChanged(Vec<AppWindow>),
    AudioChanged(Audio),
    /// From 0 to 1; `None` without a monitor that lets it be set.
    BrightnessChanged(Option<f32>),
    /// The media players, the one in use first.
    PlayersChanged(Vec<Player>),
    TrayChanged(Vec<TrayItem>),
    /// The open menu, when it opens and whenever it changes.
    TrayMenuChanged(TrayMenu),
    Telemetry(Telemetry),
    NotificationReceived(Notification),
    /// The application withdrew the notification.
    NotificationWithdrawn(u32),
}

/// What the machine reports; `None` for what it does not have.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Telemetry {
    pub battery: Option<BatteryStatus>,
    pub cpu: Option<CpuStatus>,
    pub memory: Option<MemoryStatus>,
}
