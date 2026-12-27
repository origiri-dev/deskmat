//! The launcher: finds an application and starts it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use deskmat_core::config::LauncherConfig;
use deskmat_platform::{
    Anchor, KeyboardInteractivity, Layer, Margin, Surface, SurfaceSpec, Windows,
};
use deskmat_services::apps::{DesktopApp, search};
use deskmat_ui::{AppItem, LauncherWindow};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::applications::Applications;
use crate::bars::{Opened, opened, rows};
use crate::pictures::Pictures;
use crate::shell;

/// Between two icons that are loaded ahead, for whatever else there is to do.
const PAUSE: Duration = Duration::from_millis(20);

pub struct Launcher {
    pub window: LauncherWindow,
    surface: Surface,
    applications: Rc<Applications>,
    max_results: Cell<usize>,
    pinned: RefCell<Vec<String>>,
    query: RefCell<String>,
    pictures: Rc<Pictures>,
    /// Runs while icons are loaded ahead.
    loading: Timer,
}

impl Launcher {
    pub fn new(
        windows: &Windows,
        config: &LauncherConfig,
        applications: Rc<Applications>,
        pictures: Rc<Pictures>,
    ) -> Result<Self> {
        let spec = SurfaceSpec {
            namespace: "deskmat-launcher",
            layer: Layer::Overlay,
            output: None,
            anchor: Anchor::empty(),
            size: (config.width, config.height),
            margin: Margin::default(),
            exclusive_zone: 0,
            keyboard: KeyboardInteractivity::Exclusive,
            takes_pointer: true,
            closes_on_outside_press: true,
        };
        let (window, surface) = windows.create(spec, LauncherWindow::new)?;
        let launcher = Self {
            window,
            surface,
            applications,
            max_results: Cell::new(config.max_results),
            pinned: RefCell::new(config.pinned.clone()),
            query: RefCell::default(),
            pictures,
            loading: Timer::default(),
        };
        launcher.load_icons();
        Ok(launcher)
    }

    /// Load the icons one by one, so that the first time it opens does not
    /// have to wait for all of them.
    fn load_icons(&self) {
        let mut icons: Vec<String> = self
            .applications
            .all()
            .iter()
            .filter_map(|app| app.icon.clone())
            .collect();
        let pictures = Rc::clone(&self.pictures);
        self.loading
            .start(TimerMode::Repeated, PAUSE, move || match icons.pop() {
                Some(icon) => {
                    pictures.icon(&icon);
                }
                None => shell::with(|shell| shell.launcher.loading.stop()),
            });
    }

    pub fn configure(&self, config: &LauncherConfig) {
        self.max_results.set(config.max_results);
        self.surface
            .update(|spec| spec.size = (config.width, config.height));
        self.pinned.replace(config.pinned.clone());
        if self.is_open() {
            self.show();
        }
    }

    pub fn is_open(&self) -> bool {
        self.surface.is_shown()
    }

    pub fn opened(&self) -> Opened {
        opened(&self.surface)
    }

    pub fn open(&self, output: Option<&str>) -> Result<()> {
        self.surface
            .update(|spec| spec.output = output.map(String::from));
        self.applications.refresh();
        self.window.invoke_start();
        self.window.show()?;
        Ok(())
    }

    pub fn close(&self) -> Result<()> {
        self.window.hide()?;
        Ok(())
    }

    pub fn search(&self, query: &str) {
        self.query.replace(query.to_string());
        self.show();
        self.window.set_selected(0);
    }

    /// The pinned ones as they are once `id` is pinned, or no longer is.
    pub fn toggled(&self, id: &str) -> Vec<String> {
        let mut pinned = self.pinned.borrow().clone();
        match pinned.iter().position(|known| known == id) {
            Some(index) => {
                pinned.remove(index);
            }
            None => pinned.push(id.to_string()),
        }
        pinned
    }

    fn show(&self) {
        let apps = self.applications.all();
        let query = self.query.borrow();
        let mut found = search(&apps, &query, &self.applications.usage());
        let pinned = self.pinned.borrow();
        let place = |app: &DesktopApp| pinned.iter().position(|id| *id == app.id);
        if query.is_empty() {
            // Stable: the others stay in the order they were found in.
            found.sort_by_key(|app| place(app).unwrap_or(usize::MAX));
        } else {
            found.truncate(self.max_results.get());
        }
        let items = found
            .into_iter()
            .map(|app| self.item(app, place(app).is_some()))
            .collect();
        self.window.set_apps(rows(self.window.get_apps(), items));
    }

    fn item(&self, app: &DesktopApp, is_pinned: bool) -> AppItem {
        let icon = app
            .icon
            .as_deref()
            .and_then(|name| self.pictures.icon(name));
        AppItem {
            id: app.id.as_str().into(),
            name: app.name.as_str().into(),
            comment: app.comment.as_deref().unwrap_or_default().into(),
            has_icon: icon.is_some(),
            icon: icon.unwrap_or_default(),
            is_pinned,
        }
    }
}
