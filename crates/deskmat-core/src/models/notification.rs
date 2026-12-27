//! Desktop notification models.

use std::path::PathBuf;
use std::time::Duration;

/// Urgency level for notifications.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

/// Action offered with a notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationAction {
    pub key: String,
    pub label: String,
}

/// The action a press on the notification itself runs.
pub const DEFAULT_ACTION: &str = "default";

/// The picture of a notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationImage {
    /// An icon name, to look up in the icon theme.
    Icon(String),
    File(PathBuf),
    /// Straight RGBA, `width * height * 4` bytes.
    Pixels {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
}

/// How long a popup stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timeout {
    /// As the shell is configured.
    Default,
    Never,
    After(Duration),
}

/// A desktop notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub id: u32,
    pub app_name: String,
    pub image: Option<NotificationImage>,
    pub summary: String,
    /// Plain text: markup is already removed.
    pub body: String,
    pub urgency: Urgency,
    pub actions: Vec<NotificationAction>,
    pub timeout: Timeout,
    /// Not worth keeping once its popup is gone.
    pub transient: bool,
    /// Stays after one of its actions ran.
    pub resident: bool,
}

/// Why a notification is gone, as `org.freedesktop.Notifications` numbers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum CloseReason {
    Expired = 1,
    Dismissed = 2,
    Withdrawn = 3,
}

/// What the shell tells the application that sent a notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationReply {
    ActionInvoked { id: u32, key: String },
    Closed { id: u32, reason: CloseReason },
}
