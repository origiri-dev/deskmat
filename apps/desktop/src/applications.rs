//! The installed applications, for whatever shows or starts them.

use std::cell::{Ref, RefCell};
use std::collections::HashMap;

use deskmat_services::apps::{DesktopApp, Usage, find_by_class, scan_applications};
use tracing::{error, warn};

pub struct Applications {
    all: RefCell<Vec<DesktopApp>>,
    usage: RefCell<Usage>,
    /// The ids of those windows were found to belong to, by their class.
    by_class: RefCell<HashMap<String, Option<String>>>,
}

impl Applications {
    pub fn new() -> Self {
        Self {
            all: RefCell::new(scan_applications()),
            usage: RefCell::new(Usage::load()),
            by_class: RefCell::default(),
        }
    }

    /// Applications come and go while the shell runs.
    pub fn refresh(&self) {
        self.all.replace(scan_applications());
        self.by_class.borrow_mut().clear();
    }

    pub fn all(&self) -> Ref<'_, Vec<DesktopApp>> {
        self.all.borrow()
    }

    pub fn usage(&self) -> Ref<'_, Usage> {
        self.usage.borrow()
    }

    pub fn get(&self, id: &str) -> Option<DesktopApp> {
        self.all.borrow().iter().find(|app| app.id == id).cloned()
    }

    /// The id of the application windows of `class` belong to.
    pub fn of_class(&self, class: &str) -> Option<String> {
        if let Some(known) = self.by_class.borrow().get(class) {
            return known.clone();
        }
        let find = || find_by_class(&self.all.borrow(), class).map(|app| app.id.clone());
        let id = find().or_else(|| {
            // It may have been installed since.
            self.all.replace(scan_applications());
            find()
        });
        self.by_class
            .borrow_mut()
            .insert(class.to_string(), id.clone());
        id
    }

    pub fn launch(&self, id: &str) {
        let Some(app) = self.get(id) else {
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
}
