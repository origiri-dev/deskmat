//! A menu beside the button on the bar that opened it.

use std::cell::{Cell, RefCell};

use anyhow::Result;
use deskmat_core::config::BarPosition;
use deskmat_platform::{Surface, Windows};
use deskmat_ui::{MenuItem, MenuWindow};
use slint::ComponentHandle;

use crate::bars::{Opened, opened, rows};
use crate::panel::{self, Place};

const MIN_WIDTH: u32 = 180;
const MAX_WIDTH: u32 = 480;
const MAX_HEIGHT: u32 = 640;

pub struct Menu {
    pub window: MenuWindow,
    surface: Surface,
    bar: Cell<BarPosition>,
    place: RefCell<Place>,
}

impl Menu {
    pub fn new(windows: &Windows) -> Result<Self> {
        let (window, surface) =
            windows.create(panel::spec("deskmat-menu", MIN_WIDTH), MenuWindow::new)?;
        Ok(Self {
            window,
            surface,
            bar: Cell::default(),
            place: RefCell::default(),
        })
    }

    pub fn configure(&self, bar: BarPosition) {
        self.bar.set(bar);
        self.fit();
    }

    /// Fit the menu to what it shows, beside its button.
    pub fn fit(&self) {
        let size = |length: f32| length.ceil() as u32;
        let width = size(self.window.get_content_width()).clamp(MIN_WIDTH, MAX_WIDTH);
        let height = size(self.window.get_content_height()).clamp(1, MAX_HEIGHT);
        self.surface.update(|spec| {
            spec.size = (width, height);
            panel::beside(spec, self.bar.get(), &self.place.borrow());
        });
    }

    pub fn opened(&self) -> Opened {
        opened(&self.surface)
    }

    pub fn open(&self, place: Place, items: Vec<MenuItem>) -> Result<()> {
        self.surface
            .update(|spec| spec.output = Some(place.output.clone()));
        self.place.replace(place);
        self.show(items);
        self.fit();
        self.window.show()?;
        self.window.invoke_start();
        Ok(())
    }

    /// Change what it shows.
    pub fn show(&self, items: Vec<MenuItem>) {
        self.window.set_items(rows(self.window.get_items(), items));
    }

    pub fn close(&self) -> Result<()> {
        self.window.hide()?;
        Ok(())
    }
}
