//! The system tray on screen: the icons on the bar, and the menu of one of them.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use anyhow::Result;
use deskmat_core::models::{Picture, TrayCommand, TrayItem, TrayMenu, TrayMenuEntry, TrayMenuKind};
use deskmat_platform::Windows;
use deskmat_ui::{MenuItem, MenuItemKind, TrayIcon};
use tokio::sync::mpsc;

use crate::menu::Menu;
use crate::panel::Place;
use crate::pictures::Pictures;

/// What a notch of a wheel is to the platform and to applications.
const NOTCH: (f32, f32) = (48.0, 120.0);

/// The icon the user pressed, whose menu may be coming.
struct Pressed {
    item: String,
    place: Place,
    /// Its menu has not come yet.
    is_awaited: bool,
}

pub struct Tray {
    pub menu: Menu,
    icons: RefCell<Vec<TrayIcon>>,
    pressed: RefCell<Option<Pressed>>,
    shown: RefCell<Option<TrayMenu>>,
    /// The submenus that are open.
    expanded: RefCell<HashSet<i32>>,
    commands: mpsc::UnboundedSender<TrayCommand>,
    pictures: Rc<Pictures>,
}

impl Tray {
    pub fn new(
        windows: &Windows,
        commands: mpsc::UnboundedSender<TrayCommand>,
        pictures: Rc<Pictures>,
    ) -> Result<Self> {
        Ok(Self {
            menu: Menu::new(windows)?,
            icons: RefCell::default(),
            pressed: RefCell::default(),
            shown: RefCell::default(),
            expanded: RefCell::default(),
            commands,
            pictures,
        })
    }

    /// What the bar shows.
    pub fn icons(&self) -> Vec<TrayIcon> {
        self.icons.borrow().clone()
    }

    pub fn change(&self, items: Vec<TrayItem>) -> Result<()> {
        let is_gone = self
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|menu| items.iter().all(|item| item.id != menu.item));
        self.icons
            .replace(items.iter().map(|item| self.icon(item)).collect());
        if is_gone {
            return self.close();
        }
        self.mark_open();
        Ok(())
    }

    /// The user pressed the icon of `item`.
    pub fn press(&self, item: &str, place: Place, wants_menu: bool) {
        self.pressed.replace(Some(Pressed {
            item: item.to_string(),
            place,
            is_awaited: true,
        }));
        let item = item.to_string();
        self.send(if wants_menu {
            TrayCommand::OpenMenu(item)
        } else {
            TrayCommand::Activate(item)
        });
    }

    pub fn press_secondary(&self, item: &str) {
        self.send(TrayCommand::ActivateSecondary(item.to_string()));
    }

    pub fn scroll(&self, item: &str, x: f32, y: f32) {
        let distance = |pixels: f32| (pixels / NOTCH.0 * NOTCH.1).round() as i32;
        self.send(TrayCommand::Scroll {
            item: item.to_string(),
            x: distance(x),
            y: distance(y),
        });
    }

    /// Whether `menu` is to be opened, being the one the user asked for.
    pub fn is_awaited(&self, menu: &TrayMenu) -> bool {
        !menu.entries.is_empty()
            && self
                .pressed
                .borrow()
                .as_ref()
                .is_some_and(|pressed| pressed.is_awaited && pressed.item == menu.item)
    }

    pub fn open(&self, menu: TrayMenu) -> Result<()> {
        let place = self.pressed.borrow_mut().as_mut().map(|pressed| {
            pressed.is_awaited = false;
            pressed.place.clone()
        });
        self.shown.replace(Some(menu));
        self.mark_open();
        self.menu.open(place.unwrap_or_default(), self.items())
    }

    /// The application changed the open menu.
    pub fn update(&self, menu: TrayMenu) {
        let is_open = self
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|open| open.item == menu.item);
        if is_open {
            self.shown.replace(Some(menu));
            self.menu.show(self.items());
        }
    }

    pub fn close(&self) -> Result<()> {
        if let Some(menu) = self.shown.take() {
            self.expanded.borrow_mut().clear();
            self.mark_open();
            self.send(TrayCommand::CloseMenu(menu.item));
        }
        self.menu.close()
    }

    pub fn toggle_submenu(&self, id: i32) {
        let opens = {
            let mut expanded = self.expanded.borrow_mut();
            let opens = expanded.insert(id);
            if !opens {
                expanded.remove(&id);
            }
            opens
        };
        if opens {
            self.send(TrayCommand::OpenSubmenu(id));
        }
        self.menu.show(self.items());
    }

    pub fn choose(&self, id: i32) -> Result<()> {
        self.send(TrayCommand::Choose(id));
        // What sets something leaves the menu open, and shows what it did.
        let stays = self.shown.borrow().as_ref().is_some_and(|menu| {
            find(&menu.entries, id).is_some_and(|entry| {
                matches!(
                    entry.kind,
                    TrayMenuKind::Toggle { .. } | TrayMenuKind::Radio { .. }
                )
            })
        });
        if stays { Ok(()) } else { self.close() }
    }

    fn send(&self, command: TrayCommand) {
        // Without the service there are no icons either.
        let _ = self.commands.send(command);
    }

    fn mark_open(&self) {
        let menu = self.shown.borrow();
        for icon in self.icons.borrow_mut().iter_mut() {
            icon.is_open = menu.as_ref().is_some_and(|menu| icon.id == menu.item);
        }
    }

    fn icon(&self, item: &TrayItem) -> TrayIcon {
        let found = item
            .icons
            .iter()
            .find_map(|picture| Some((self.pictures.picture(picture)?, picture.is_symbolic())));
        TrayIcon {
            id: item.id.as_str().into(),
            title: item.title.as_str().into(),
            has_icon: found.is_some(),
            is_symbolic: found.as_ref().is_some_and(|(_, is_symbolic)| *is_symbolic),
            icon: found.map(|(icon, _)| icon).unwrap_or_default(),
            is_open: false,
        }
    }

    fn items(&self) -> Vec<MenuItem> {
        let mut items = Vec::new();
        if let Some(menu) = &*self.shown.borrow() {
            self.add_entries(&menu.entries, 0, &mut items);
        }
        items
    }

    fn add_entries(&self, entries: &[TrayMenuEntry], depth: i32, items: &mut Vec<MenuItem>) {
        for entry in entries {
            let expanded = self.expanded.borrow().contains(&entry.id);
            let (kind, checked) = match entry.kind {
                TrayMenuKind::Action => (MenuItemKind::Action, false),
                TrayMenuKind::Toggle { is_on } => (MenuItemKind::Toggle, is_on),
                TrayMenuKind::Radio { is_on } => (MenuItemKind::Radio, is_on),
                TrayMenuKind::Submenu(_) => (MenuItemKind::Submenu, false),
                TrayMenuKind::Separator => (MenuItemKind::Separator, false),
            };
            let icon = entry
                .icon
                .as_ref()
                .and_then(|icon| self.pictures.picture(icon));
            items.push(MenuItem {
                id: entry.id,
                depth,
                kind,
                label: entry.label.as_str().into(),
                has_icon: icon.is_some(),
                icon: icon.unwrap_or_default(),
                is_symbolic: entry.icon.as_ref().is_some_and(Picture::is_symbolic),
                enabled: entry.is_enabled,
                checked,
                expanded,
            });
            if expanded && let TrayMenuKind::Submenu(below) = &entry.kind {
                self.add_entries(below, depth + 1, items);
            }
        }
    }
}

/// The entry `id`, at any depth.
fn find(entries: &[TrayMenuEntry], id: i32) -> Option<&TrayMenuEntry> {
    entries.iter().find_map(|entry| {
        if entry.id == id {
            return Some(entry);
        }
        match &entry.kind {
            TrayMenuKind::Submenu(below) => find(below, id),
            _ => None,
        }
    })
}
