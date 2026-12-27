//! `deskmat-core`: Domain models, configuration, and shared events for the `deskmat` Wayland shell.

pub mod clock;
pub mod config;
pub mod error;
pub mod events;
pub mod models;

pub use config::{BarConfig, BarPosition, DeskmatConfig, LauncherConfig, NotificationConfig};
pub use error::{CoreError, Result};
pub use events::{ShellEvent, Telemetry};
pub use models::*;
