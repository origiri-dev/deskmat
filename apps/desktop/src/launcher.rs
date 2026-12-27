//! The launcher: finds an application and starts it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use anyhow::Result;
use deskmat_core::config::LauncherConfig;
use deskmat_platform::{
    Anchor, KeyboardInteractivity, Layer, Margin, Surface, SurfaceSpec, Windows,
};
use deskmat_services::apps::{DesktopApp, Usage, scan_applications, search};
use deskmat_ui::{AppItem, LauncherWindow};
use slint::{ComponentHandle, ModelRc, VecModel};
use tracing::{error, warn};

use crate::bars::{Opened, opened};
use crate::pictures::Pictures;

pub struct Launcher {
    pub window: LauncherWindow,
    surface: Surface,
    apps: RefCell<Vec<DesktopApp>>,
    usage: RefCell<Usage>,
    max_results: Cell<usize>,
    pictures: Rc<Pictures>,
}

impl Launcher {
    pub fn new(windows: &Windows, config: &LauncherConfig, pictures: Rc<Pictures>) -> Result<Self> {
        let spec = SurfaceSpec {
            namespace: "deskmat-launcher",
            layer: Layer::Overlay,
            output: None,
            anchor: Anchor::empty(),
            size: (config.width, config.height),
            margin: Margin::default(),
            exclusive_zone: 0,
            keyboard: KeyboardInteractivity::Exclusive,
            closes_on_outside_press: true,
        };
        let (window, surface) = windows.create(spec, LauncherWindow::new)?;
        Ok(Self {
            window,
            surface,
            apps: RefCell::new(scan_applications()),
            usage: RefCell::new(Usage::load()),
            max_results: Cell::new(config.max_results),
            pictures,
        })
    }

    pub fn configure(&self, config: &LauncherConfig) {
        self.max_results.set(config.max_results);
        self.surface
            .update(|spec| spec.size = (config.width, config.height));
    }

    pub fn is_open(&self) -> bool {
        self.surface.is_shown()
    }

    pub fn opened(&self) -> Opened {
        opened(&self.surface)
    }

    pub fn app_count(&self) -> usize {
        self.apps.borrow().len()
    }

    pub fn open(&self, output: Option<&str>) -> Result<()> {
        self.surface
            .update(|spec| spec.output = output.map(String::from));
        // Applications come and go while the shell runs.
        self.apps.replace(scan_applications());
        self.window.invoke_start();
        self.window.show()?;
        Ok(())
    }

    pub fn close(&self) -> Result<()> {
        self.window.hide()?;
        Ok(())
    }

    pub fn search(&self, query: &str) {
        let apps = self.apps.borrow();
        let found: Vec<AppItem> = search(&apps, query, &self.usage.borrow())
            .into_iter()
            .take(self.max_results.get())
            .map(|app| self.item(app))
            .collect();
        self.window.set_apps(ModelRc::new(VecModel::from(found)));
        self.window.set_selected(0);
    }

    pub fn launch(&self, id: &str) {
        let apps = self.apps.borrow();
        let Some(app) = apps.iter().find(|app| app.id == id) else {
            return;
        };
        if let Err(error) = app.launch() {
            error!("Failed to launch {}: {error:#}", app.name);
            return;
        }
        if let Err(error) = self.usage.borrow_mut().launched(id) {
            warn!("The launch is not remembered: {error:#}");
        }
    }

    fn item(&self, app: &DesktopApp) -> AppItem {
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
        }
    }
}
