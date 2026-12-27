//! The display that shows for a moment what a key did to a level.

use std::time::Duration;

use anyhow::Result;
use deskmat_platform::{Anchor, Margin, SurfaceSpec, Windows};
use deskmat_ui::{LevelDisplay, LevelKind};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::panel;

/// How long it stays.
const SHOWN_FOR: Duration = Duration::from_secs(2);

pub struct Display {
    pub window: LevelDisplay,
    hide: Timer,
}

impl Display {
    pub fn new(windows: &Windows) -> Result<Self> {
        let (window, _) = windows.create(
            SurfaceSpec {
                anchor: Anchor::BOTTOM,
                size: (300, 56),
                margin: Margin {
                    bottom: 80,
                    ..Margin::default()
                },
                takes_pointer: false,
                ..panel::corner("deskmat-osd", 300)
            },
            LevelDisplay::new,
        )?;
        Ok(Self {
            window,
            hide: Timer::default(),
        })
    }

    pub fn show(&self, kind: LevelKind, level: f32, is_off: bool) -> Result<()> {
        self.window.set_kind(kind);
        self.window.set_level(level);
        self.window.set_is_off(is_off);
        self.window.show()?;
        let window = self.window.as_weak();
        self.hide.start(TimerMode::SingleShot, SHOWN_FOR, move || {
            if let Some(window) = window.upgrade()
                && let Err(error) = window.hide()
            {
                tracing::error!("Failed to hide a level: {error}");
            }
        });
        Ok(())
    }

    /// Something else shows the level now.
    pub fn hide(&self) -> Result<()> {
        self.window.hide()?;
        Ok(())
    }
}

/// The next multiple of `step` above or below `level`. Up ends at full, but
/// what is above that already does not get less by it.
pub fn stepped(level: f32, step: f32, up: bool) -> f32 {
    let steps = level / step;
    // What is almost at a multiple counts as being there.
    if up {
        let next = ((steps + 0.1).floor() + 1.0) * step;
        next.min(1.0).max(level)
    } else {
        (((steps - 0.1).ceil() - 1.0) * step).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_end_on_whole_multiples_and_within_the_range() {
        let percent = |level: f32, up| (stepped(level, 0.05, up) * 100.0).round() as i32;
        assert_eq!(percent(0.69, true), 70);
        assert_eq!(percent(0.70, true), 75);
        assert_eq!(percent(0.69, false), 65);
        assert_eq!(percent(0.70, false), 65);
        assert_eq!(percent(0.98, true), 100);
        assert_eq!(percent(1.2, true), 120);
        assert_eq!(percent(1.2, false), 115);
        assert_eq!(percent(0.02, false), 0);
    }
}
