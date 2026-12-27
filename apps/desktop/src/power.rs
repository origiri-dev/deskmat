//! The menu that ends the session.

use anyhow::Result;
use deskmat_core::models::PowerAction;
use deskmat_platform::{Anchor, Surface, SurfaceSpec, Windows};
use deskmat_ui::{PowerChoice, PowerMenu};
use slint::ComponentHandle;

use crate::bars::{Opened, opened};
use crate::panel;

pub struct Power {
    pub window: PowerMenu,
    surface: Surface,
}

impl Power {
    pub fn new(windows: &Windows) -> Result<Self> {
        let spec = SurfaceSpec {
            // In the middle of the screen.
            anchor: Anchor::empty(),
            ..panel::spec("deskmat-power-menu", 1)
        };
        let (window, surface) = windows.create(spec, PowerMenu::new)?;
        Ok(Self { window, surface })
    }

    pub fn opened(&self) -> Opened {
        opened(&self.surface)
    }

    pub fn is_open(&self) -> bool {
        self.surface.is_shown()
    }

    /// Fit the menu to what it shows.
    pub fn fit(&self) {
        let size = |length: f32| (length.ceil() as u32).max(1);
        self.surface.update(|spec| {
            spec.size = (
                size(self.window.get_content_width()),
                size(self.window.get_content_height()),
            );
        });
    }

    pub fn open(&self, output: Option<&str>) -> Result<()> {
        self.surface
            .update(|spec| spec.output = output.map(String::from));
        self.fit();
        self.window.show()?;
        self.window.invoke_start();
        Ok(())
    }

    pub fn close(&self) -> Result<()> {
        // What the user no longer sees must not happen.
        self.window.invoke_call_off();
        self.window.hide()?;
        Ok(())
    }
}

/// What `choice` does to the machine; `None` for locking, which leaves it alone.
pub fn action(choice: PowerChoice) -> Option<PowerAction> {
    Some(match choice {
        PowerChoice::Lock => return None,
        PowerChoice::Suspend => PowerAction::Suspend,
        PowerChoice::Reboot => PowerAction::Reboot,
        PowerChoice::LogOut => PowerAction::LogOut,
        PowerChoice::ShutDown => PowerAction::ShutDown,
        PowerChoice::Firmware => PowerAction::RebootToFirmware,
    })
}
