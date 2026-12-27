//! The applications on the bar: those the user pinned, and those with windows
//! on the workspaces in sight.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use anyhow::Result;
use deskmat_core::config::{BarPosition, TaskbarConfig};
use deskmat_core::models::AppWindow;
use deskmat_platform::Windows;
use deskmat_ui::{MenuItem, MenuItemKind, TaskItem};

use crate::applications::Applications;
use crate::menu::Menu;
use crate::panel::Place;
use crate::pictures::Pictures;

/// The entries of the menu. The windows of the application come after them.
const NEW_WINDOW: i32 = 0;
const PIN: i32 = 1;
const CLOSE: i32 = 2;
const SEPARATOR: i32 = 3;
const FIRST_WINDOW: i32 = 4;

/// What the bars show.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tasks {
    /// By the name of the output, for those with windows.
    on: BTreeMap<String, Vec<TaskItem>>,
    /// On any other one.
    elsewhere: Vec<TaskItem>,
}

impl Tasks {
    pub fn on(&self, output: &str) -> &[TaskItem] {
        self.on.get(output).unwrap_or(&self.elsewhere)
    }
}

/// What the user wants done with windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowRequest {
    Focus(String),
    Close(Vec<String>),
}

/// An application and its windows.
#[derive(Debug, Clone, PartialEq)]
struct Task {
    /// The application's id, or what its windows call themselves.
    key: String,
    is_pinned: bool,
    windows: Vec<AppWindow>,
}

impl Task {
    /// The one `click` is about: the next one if one of them is in use, else
    /// the one used last. Those on `output` in sight come before others.
    fn next_window<'a>(&'a self, output: &'a str) -> Option<&'a AppWindow> {
        let here: Vec<&AppWindow> = self.windows_on(output).collect();
        let windows = if here.is_empty() {
            self.windows.iter().collect()
        } else {
            here
        };
        match windows.iter().position(|window| window.age == 0) {
            Some(current) => Some(windows[(current + 1) % windows.len()]),
            None => windows.into_iter().min_by_key(|window| window.age),
        }
    }

    fn windows_on<'a>(&'a self, output: &'a str) -> impl Iterator<Item = &'a AppWindow> {
        self.windows
            .iter()
            .filter(move |window| window.is_shown && window.monitor == output)
    }
}

pub struct Taskbar {
    pub menu: Menu,
    /// The one whose menu is open, and the windows it lists.
    menu_of: RefCell<Option<Task>>,
    pinned: RefCell<Vec<String>>,
    windows: RefCell<Vec<AppWindow>>,
    tasks: RefCell<Vec<Task>>,
    shown: RefCell<Tasks>,
    applications: Rc<Applications>,
    pictures: Rc<Pictures>,
}

impl Taskbar {
    pub fn new(
        windows: &Windows,
        applications: Rc<Applications>,
        pictures: Rc<Pictures>,
    ) -> Result<Self> {
        Ok(Self {
            menu: Menu::new(windows)?,
            menu_of: RefCell::default(),
            pinned: RefCell::default(),
            windows: RefCell::default(),
            tasks: RefCell::default(),
            shown: RefCell::default(),
            applications,
            pictures,
        })
    }

    pub fn configure(&self, config: &TaskbarConfig, bar: BarPosition) {
        self.menu.configure(bar);
        self.pinned.replace(config.pinned.clone());
        self.update();
    }

    pub fn change(&self, windows: Vec<AppWindow>) {
        self.windows.replace(windows);
        self.update();
    }

    /// What the bars show.
    pub fn tasks(&self) -> Tasks {
        self.shown.borrow().clone()
    }

    /// The user clicked the task `key` on the bar of `output`.
    pub fn click(&self, key: &str, output: &str) -> Option<WindowRequest> {
        let task = self.task(key)?;
        let Some(window) = task.next_window(output) else {
            self.applications.launch(key);
            return None;
        };
        // It is the only one, and in use already.
        (window.age != 0).then(|| WindowRequest::Focus(window.address.clone()))
    }

    /// Start the application, whether or not it runs.
    pub fn launch(&self, key: &str) {
        self.applications.launch(key);
    }

    pub fn open_menu(&self, key: &str, place: Place) -> Result<()> {
        let Some(task) = self.task(key) else {
            return Ok(());
        };
        let items = self.menu_items(&task);
        self.menu_of.replace(Some(task));
        self.update();
        self.menu.open(place, items)
    }

    pub fn close_menu(&self) -> Result<()> {
        if self.menu_of.take().is_some() {
            self.update();
        }
        self.menu.close()
    }

    /// What the menu's `entry` asks for.
    pub fn choose(&self, entry: i32) -> Option<Choice> {
        let task = self.menu_of.borrow().clone()?;
        match entry {
            NEW_WINDOW => {
                self.applications.launch(&task.key);
                None
            }
            PIN => {
                let mut pinned = self.pinned.borrow().clone();
                if task.is_pinned {
                    pinned.retain(|key| *key != task.key);
                } else {
                    pinned.push(task.key);
                }
                Some(Choice::Pinned(pinned))
            }
            CLOSE => Some(Choice::Window(WindowRequest::Close(
                task.windows
                    .into_iter()
                    .map(|window| window.address)
                    .collect(),
            ))),
            _ => {
                let index = usize::try_from(entry - FIRST_WINDOW).ok()?;
                let window = task.windows.into_iter().nth(index)?;
                Some(Choice::Window(WindowRequest::Focus(window.address)))
            }
        }
    }

    fn task(&self, key: &str) -> Option<Task> {
        self.tasks
            .borrow()
            .iter()
            .find(|task| task.key == key)
            .cloned()
    }

    fn update(&self) {
        let windows = self.windows.borrow();
        let tasks = group(
            &self.tasks.borrow(),
            &self.pinned.borrow(),
            &windows,
            |class| self.applications.of_class(class),
        );
        let outputs: BTreeSet<&str> = windows
            .iter()
            .map(|window| window.monitor.as_str())
            .collect();
        let items = |output: &str| {
            let in_use = windows
                .iter()
                .filter(|window| window.is_shown && window.monitor == output)
                .min_by_key(|window| window.age);
            tasks
                .iter()
                .filter(|task| task.is_pinned || task.windows_on(output).next().is_some())
                .map(|task| self.item(task, output, in_use))
                .collect()
        };
        self.shown.replace(Tasks {
            on: outputs
                .into_iter()
                .map(|output| (output.to_string(), items(output)))
                .collect(),
            elsewhere: items(""),
        });
        self.tasks.replace(tasks);
    }

    fn item(&self, task: &Task, output: &str, in_use: Option<&AppWindow>) -> TaskItem {
        let current = in_use.filter(|window| task.windows.contains(window));
        let app = self.applications.get(&task.key);
        let icon = app
            .as_ref()
            .and_then(|app| app.icon.as_deref())
            // Some windows of unknown applications are called like an icon.
            .or(Some(task.key.as_str()))
            .and_then(|name| self.pictures.icon(name));
        TaskItem {
            key: task.key.as_str().into(),
            name: self.name(task).into(),
            has_icon: icon.is_some(),
            icon: icon.unwrap_or_default(),
            windows: task.windows_on(output).count() as i32,
            is_running: !task.windows.is_empty(),
            is_current: current.is_some(),
            title: current
                .map(|window| window.title.as_str())
                .unwrap_or_default()
                .into(),
            is_open: self
                .menu_of
                .borrow()
                .as_ref()
                .is_some_and(|open| open.key == task.key),
        }
    }

    fn name(&self, task: &Task) -> String {
        if let Some(app) = self.applications.get(&task.key) {
            return app.name;
        }
        // Without a class the key is but an address.
        match task.windows.first() {
            Some(window) if window.class.is_empty() => window.title.clone(),
            _ => task.key.clone(),
        }
    }

    fn menu_items(&self, task: &Task) -> Vec<MenuItem> {
        let item = |id, kind, label: &str| MenuItem {
            id,
            kind,
            label: label.into(),
            enabled: true,
            ..MenuItem::default()
        };
        let action = |id, label: &str| item(id, MenuItemKind::Action, label);
        let separator = || item(SEPARATOR, MenuItemKind::Separator, "");

        let mut items: Vec<MenuItem> = (FIRST_WINDOW..)
            .zip(&task.windows)
            .map(|(id, window)| {
                let title = if window.title.is_empty() {
                    self.name(task)
                } else {
                    window.title.clone()
                };
                action(id, &title)
            })
            .collect();
        if !items.is_empty() {
            items.push(separator());
        }
        // Without its desktop file there is nothing to start.
        if let Some(app) = self.applications.get(&task.key) {
            items.push(action(
                NEW_WINDOW,
                &if task.windows.is_empty() {
                    format!("Open {}", app.name)
                } else {
                    "New window".to_string()
                },
            ));
        }
        if task.is_pinned {
            items.push(action(PIN, "Unpin from the bar"));
        } else if self.applications.get(&task.key).is_some() {
            items.push(action(PIN, "Pin to the bar"));
        }
        match task.windows.len() {
            0 => {}
            1 => items.push(action(CLOSE, "Close")),
            count => items.push(action(CLOSE, &format!("Close {count} windows"))),
        }
        items
    }
}

/// What choosing an entry of the menu asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Window(WindowRequest),
    /// These are to be the pinned ones.
    Pinned(Vec<String>),
}

/// The pinned applications, then the others that have windows, which keep
/// the order they had `before`.
fn group(
    before: &[Task],
    pinned: &[String],
    windows: &[AppWindow],
    app_of: impl Fn(&str) -> Option<String>,
) -> Vec<Task> {
    let mut by_key: Vec<Task> = pinned
        .iter()
        .chain(before.iter().map(|task| &task.key))
        .fold(Vec::new(), |mut tasks: Vec<Task>, key| {
            if tasks.iter().all(|task| task.key != *key) {
                tasks.push(Task {
                    key: key.clone(),
                    is_pinned: pinned.contains(key),
                    windows: Vec::new(),
                });
            }
            tasks
        });
    for window in windows {
        // Nothing tells to which application one without a class belongs.
        let key = if window.class.is_empty() {
            window.address.clone()
        } else {
            app_of(&window.class).unwrap_or_else(|| window.class.clone())
        };
        match by_key.iter_mut().find(|task| task.key == key) {
            Some(task) => task.windows.push(window.clone()),
            None => by_key.push(Task {
                key,
                is_pinned: false,
                windows: vec![window.clone()],
            }),
        }
    }
    by_key.retain(|task| task.is_pinned || !task.windows.is_empty());
    for task in &mut by_key {
        // The compositor reorders its list when windows are raised.
        task.windows.sort_by(|a, b| a.address.cmp(&b.address));
    }
    by_key
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(address: &str, class: &str, monitor: &str, is_shown: bool, age: u32) -> AppWindow {
        AppWindow {
            address: address.into(),
            class: class.into(),
            title: String::new(),
            monitor: monitor.into(),
            is_shown,
            age,
        }
    }

    fn keys(tasks: &[Task]) -> Vec<&str> {
        tasks.iter().map(|task| task.key.as_str()).collect()
    }

    #[test]
    fn pinned_ones_come_first_and_the_others_keep_their_order() {
        let app_of = |class: &str| (class == "Files").then(|| "org.files".to_string());
        let pinned = ["org.files".to_string(), "mail".to_string()];
        let first = group(
            &[],
            &pinned,
            &[
                window("1", "kitty", "A", true, 0),
                window("2", "Files", "A", true, 1),
                window("3", "zed", "A", true, 2),
                window("4", "", "A", true, 3),
            ],
            app_of,
        );
        assert_eq!(keys(&first), ["org.files", "mail", "kitty", "zed", "4"]);
        assert_eq!(first[0].windows.len(), 1);

        let raised = [
            window("3", "zed", "A", true, 0),
            window("1", "kitty", "A", true, 1),
        ];
        let then = group(&first, &pinned[1..], &raised, app_of);
        assert_eq!(keys(&then), ["mail", "kitty", "zed"]);
    }

    #[test]
    fn a_click_goes_to_the_last_window_and_then_through_the_others() {
        let mut task = Task {
            key: "a".into(),
            is_pinned: false,
            windows: vec![
                window("1", "a", "A", true, 5),
                window("2", "a", "A", true, 3),
                window("3", "a", "B", true, 1),
                window("4", "a", "A", false, 2),
            ],
        };
        let next = |task: &Task, output| {
            task.next_window(output)
                .map(|window| window.address.clone())
                .unwrap_or_default()
        };
        assert_eq!(next(&task, "A"), "2");
        assert_eq!(next(&task, "B"), "3");
        // None of them is in sight there.
        assert_eq!(next(&task, "C"), "3");
        task.windows[1].age = 0;
        assert_eq!(next(&task, "A"), "1");
        task.windows.clear();
        assert_eq!(next(&task, "A"), "");
    }
}
