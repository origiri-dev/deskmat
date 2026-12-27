//! The calendar behind the clock.

use anyhow::Result;
use deskmat_core::clock::Moment;
use deskmat_platform::Windows;
use deskmat_ui::CalendarPanel;

use crate::panel::{Panel, Place};

pub struct Calendar {
    pub panel: Panel<CalendarPanel>,
}

impl Calendar {
    pub fn new(windows: &Windows) -> Result<Self> {
        let panel = Panel::new(windows, "deskmat-calendar-panel", CalendarPanel::new)?;
        Ok(Self { panel })
    }

    pub fn show(&self, now: Moment) {
        let today = now.day();
        let window = &self.panel.window;
        window.set_today_year(today.year());
        window.set_today_month(u8::from(today.month()).into());
        window.set_today_day(today.day().into());
    }

    pub fn open(&self, place: Place) -> Result<()> {
        self.panel.open(place)?;
        self.panel.window.invoke_start();
        Ok(())
    }

    pub fn close(&self) -> Result<()> {
        self.panel.close()
    }
}
