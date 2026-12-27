//! Domain models for the `deskmat` desktop shell.

pub mod audio;
pub mod brightness;
pub mod media;
pub mod notification;
pub mod picture;
pub mod power;
pub mod system;
pub mod tray;
pub mod window;
pub mod workspace;

pub use audio::{Audio, AudioChange, AudioCommand, AudioItem, AudioTarget};
pub use brightness::BrightnessCommand;
pub use media::{Playback, Player, PlayerAction, PlayerCommand};
pub use notification::{
    CloseReason, DEFAULT_ACTION, Notification, NotificationAction, NotificationReply, Timeout,
    Urgency,
};
pub use picture::Picture;
pub use power::PowerAction;
pub use system::{AudioStatus, BatteryState, BatteryStatus, CpuStatus, MemoryStatus, NetworkState};
pub use tray::{TrayCommand, TrayItem, TrayMenu, TrayMenuEntry, TrayMenuKind};
pub use window::AppWindow;
pub use workspace::Workspace;
