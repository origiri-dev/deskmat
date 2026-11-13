//! `deskmat-services`: System, Hyprland, Notification, MPRIS, and Desktop App services for `deskmat`.

pub mod apps;
pub mod hyprland;
pub mod mpris;
pub mod notifications;
pub mod system;

pub use apps::{filter_applications, scan_applications, DesktopApp};
pub use hyprland::HyprlandService;
pub use mpris::MprisService;
pub use notifications::NotificationServer;
pub use system::SystemMonitorService;
