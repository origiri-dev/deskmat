//! Domain models for the `deskmat` desktop shell.

pub mod mpris;
pub mod notification;
pub mod system;
pub mod workspace;

pub use mpris::{MprisPlayer, PlaybackStatus};
pub use notification::{Notification, NotificationAction, NotificationUrgency};
pub use system::{AudioStatus, BatteryState, BatteryStatus, CpuStatus, MemoryStatus, NetworkState};
pub use workspace::{MonitorId, MonitorInfo, WindowInfo, Workspace};
