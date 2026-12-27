//! A menu that grows out of the button on the bar that opened it.

use anyhow::Result;
use deskmat_platform::Windows;
use deskmat_ui::{MenuItem, MenuWindow};

use crate::bars::rows;
use crate::panel::{Panel, Place};

pub struct Menu(pub Panel<MenuWindow>);

impl Menu {
    pub fn new(windows: &Windows) -> Result<Self> {
        Ok(Self(Panel::new(windows, "deskmat-menu", MenuWindow::new)?))
    }

    pub fn open(&self, place: Place, items: Vec<MenuItem>) -> Result<()> {
        self.show(items);
        self.0.open(place)?;
        self.0.window.invoke_start();
        Ok(())
    }

    /// Change what it shows.
    pub fn show(&self, items: Vec<MenuItem>) {
        let window = &self.0.window;
        window.set_items(rows(window.get_items(), items));
    }

    pub fn close(&self) -> Result<()> {
        self.0.close()
    }
}
