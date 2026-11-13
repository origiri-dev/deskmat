//! `deskmat-core`: Domain models, configuration, and shared events for the `deskmat` Wayland shell.

pub mod config;
pub mod error;
pub mod events;
pub mod models;

pub use config::{AnchorPosition, BarConfig, LauncherConfig, NotificationConfig, DeskmatConfig};
pub use error::{CoreError, Result};
pub use events::ShellEvent;
pub use models::*;
