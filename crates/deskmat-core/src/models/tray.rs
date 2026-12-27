//! The system tray: icons of running applications, and their menus.

use crate::models::Picture;

/// An application's icon in the tray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    /// Where it is on the bus.
    pub id: String,
    pub title: String,
    /// The same picture in several forms, the best first. Not each of them
    /// can always be shown.
    pub icons: Vec<Picture>,
}

/// The menu of a tray item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenu {
    /// The item's id.
    pub item: String,
    pub entries: Vec<TrayMenuEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuEntry {
    pub id: i32,
    pub kind: TrayMenuKind,
    pub label: String,
    pub icon: Option<Picture>,
    pub is_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayMenuKind {
    Action,
    /// Turns something on and off.
    Toggle {
        is_on: bool,
    },
    /// One of several choices.
    Radio {
        is_on: bool,
    },
    /// May be empty until it is opened.
    Submenu(Vec<TrayMenuEntry>),
    Separator,
}

/// What the user does in the tray. Items are named by their ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayCommand {
    /// The item's main action; its menu if it has none.
    Activate(String),
    ActivateSecondary(String),
    /// By 120 for each notch of a wheel; up and left are positive.
    Scroll {
        item: String,
        x: i32,
        y: i32,
    },
    /// Report the menu, and every change of it until it is closed.
    OpenMenu(String),
    CloseMenu(String),
    /// These are about an entry of the open menu.
    OpenSubmenu(i32),
    Choose(i32),
}
