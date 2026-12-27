//! The brightness of the monitors, which all follow one level.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::Result;
use deskmat_core::config::BarPosition;
use deskmat_core::models::BrightnessCommand;
use deskmat_platform::{Surface, Windows};
use deskmat_ui::{BrightnessPanel, LevelKind};
use slint::ComponentHandle;
use tokio::sync::mpsc;

use crate::bars::{Opened, opened};
use crate::display::{Display, stepped};
use crate::panel;

/// How much a key or a notch of the wheel changes it.
const STEP: f32 = 0.05;
/// The least there is: at none, some monitors go dark.
const LEAST: f32 = 0.01;
/// What monitors report this soon after a change was asked before it.
const LAG: Duration = Duration::from_secs(1);

pub struct Brightness {
    pub panel: BrightnessPanel,
    surface: Surface,
    level: Cell<Option<f32>>,
    changed: Cell<Option<Instant>>,
    commands: mpsc::UnboundedSender<BrightnessCommand>,
    display: Rc<Display>,
}

impl Brightness {
    pub fn new(
        windows: &Windows,
        commands: mpsc::UnboundedSender<BrightnessCommand>,
        display: Rc<Display>,
    ) -> Result<Self> {
        let mut spec = panel::spec("deskmat-brightness-panel", 320);
        spec.size.1 = 56;
        let (panel, surface) = windows.create(spec, BrightnessPanel::new)?;
        Ok(Self {
            panel,
            surface,
            level: Cell::default(),
            changed: Cell::default(),
            commands,
            display,
        })
    }

    pub fn configure(&self, bar: BarPosition) {
        self.surface.update(|spec| spec.anchor = panel::anchor(bar));
    }

    /// What the bar shows; `None` without a monitor that lets it be set.
    pub fn percent(&self) -> Option<u32> {
        let level = self.level.get()?;
        Some((level * 100.0).round() as u32)
    }

    pub fn opened(&self) -> Opened {
        opened(&self.surface)
    }

    pub fn is_open(&self) -> bool {
        self.surface.is_shown()
    }

    /// Open the panel, if there is anything to set.
    pub fn open(&self, output: Option<&str>) -> Result<()> {
        if self.level.get().is_none() {
            return Ok(());
        }
        self.send(BrightnessCommand::Read);
        self.surface
            .update(|spec| spec.output = output.map(String::from));
        self.display.hide()?;
        self.panel.show()?;
        self.panel.invoke_take_focus();
        Ok(())
    }

    pub fn close(&self) -> Result<()> {
        self.panel.hide()?;
        Ok(())
    }

    /// The monitors reported `level`.
    pub fn report(&self, level: Option<f32>) -> Result<()> {
        let is_late = self
            .changed
            .get()
            .is_some_and(|changed| changed.elapsed() < LAG);
        if level.is_some() && self.level.get().is_some() && is_late {
            return Ok(());
        }
        self.show(level);
        if level.is_none() {
            self.close()?;
        }
        Ok(())
    }

    /// The monitors may be others now.
    pub fn find(&self) {
        self.send(BrightnessCommand::Find);
    }

    pub fn set(&self, level: f32) {
        let level = level.clamp(LEAST, 1.0);
        self.changed.set(Some(Instant::now()));
        self.show(Some(level));
        self.send(BrightnessCommand::Set(level));
    }

    /// Make it brighter or darker by a step.
    pub fn step(&self, up: bool) -> Result<()> {
        let Some(level) = self.level.get() else {
            return Ok(());
        };
        let level = stepped(level, STEP, up).max(LEAST);
        self.set(level);
        if self.is_open() {
            return Ok(());
        }
        self.display.show(LevelKind::Brightness, level, false)
    }

    fn show(&self, level: Option<f32>) {
        self.level.set(level);
        if let Some(level) = level {
            self.panel.set_level(level);
        }
    }

    fn send(&self, command: BrightnessCommand) {
        // Without the service there are no monitors either.
        let _ = self.commands.send(command);
    }
}
