//! Domain models for the `deskmat` desktop shell.

pub mod media;
pub mod notification;
pub mod system;
pub mod workspace;

pub use media::{Playback, Player, PlayerAction, PlayerCommand};
pub use notification::{
    CloseReason, DEFAULT_ACTION, Notification, NotificationAction, NotificationImage,
    NotificationReply, Timeout, Urgency,
};
pub use system::{AudioStatus, BatteryState, BatteryStatus, CpuStatus, MemoryStatus, NetworkState};
pub use workspace::Workspace;
