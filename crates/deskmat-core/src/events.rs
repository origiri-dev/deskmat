//! What the services tell the shell.

use crate::models::{BatteryStatus, CpuStatus, MemoryStatus, Notification, Player, Workspace};

/// An event from a service, handled on the UI thread.
#[derive(Debug, Clone, PartialEq)]
pub enum ShellEvent {
    WorkspacesChanged(Vec<Workspace>),
    /// The media players, the one in use first.
    PlayersChanged(Vec<Player>),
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
