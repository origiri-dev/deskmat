//! The calendar behind the clock.

use anyhow::Result;
use deskmat_core::clock::Moment;
use deskmat_core::config::BarPosition;
use deskmat_platform::{Surface, Windows};
use deskmat_ui::CalendarPanel;
use slint::ComponentHandle;

use crate::bars::{Opened, opened};
use crate::panel;

pub struct Calendar {
    pub panel: CalendarPanel,
    surface: Surface,
}

impl Calendar {
    pub fn new(windows: &Windows) -> Result<Self> {
        // The width is known once it is shown.
        let spec = panel::spec("deskmat-calendar-panel", 1);
        let (panel, surface) = windows.create(spec, CalendarPanel::new)?;
        Ok(Self { panel, surface })
    }

    pub fn configure(&self, bar: BarPosition) {
        self.surface.update(|spec| spec.anchor = panel::anchor(bar));
    }

    /// Fit the panel to what it shows.
    pub fn fit(&self) {
        let size = |length: f32| (length.ceil() as u32).max(1);
        self.surface.update(|spec| {
            spec.size = (
                size(self.panel.get_content_width()),
                size(self.panel.get_content_height()),
            );
        });
    }

    pub fn show(&self, now: Moment) {
        let today = now.day();
        self.panel.set_today_year(today.year());
        self.panel.set_today_month(u8::from(today.month()).into());
        self.panel.set_today_day(today.day().into());
    }

    pub fn opened(&self) -> Opened {
        opened(&self.surface)
    }

    pub fn is_open(&self) -> bool {
        self.surface.is_shown()
    }

    pub fn open(&self, output: Option<&str>) -> Result<()> {
        self.surface
            .update(|spec| spec.output = output.map(String::from));
        self.fit();
        self.panel.show()?;
        self.panel.invoke_start();
        Ok(())
    }

    pub fn close(&self) -> Result<()> {
        self.panel.hide()?;
        Ok(())
    }
}
