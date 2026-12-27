//! Sound on screen: the bar's volume, and the panel with every volume.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use deskmat_core::config::BarPosition;
use deskmat_core::models::{Audio, AudioChange, AudioCommand, AudioItem, AudioTarget};
use deskmat_platform::{Surface, Windows};
use deskmat_ui::{AudioKind, AudioPanel, DeviceItem, LevelItem, LevelKind};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use tokio::sync::mpsc;

use crate::bars::{Opened, opened};
use crate::display::{Display, stepped};
use crate::panel;
use crate::pictures::Pictures;
use crate::shell;

const WIDTH: u32 = 380;
const MAX_HEIGHT: u32 = 720;
/// How much a key or a notch of the wheel changes the volume.
const STEP: f32 = 0.05;
/// After the user changed something, the server's reports lag behind this long.
const LAG: Duration = Duration::from_millis(300);

/// What the bar shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    pub percent: u32,
    pub is_muted: bool,
}

impl From<&AudioItem> for Volume {
    fn from(item: &AudioItem) -> Self {
        Self {
            percent: (item.volume * 100.0).round() as u32,
            is_muted: item.is_muted,
        }
    }
}

pub struct Sound {
    pub panel: AudioPanel,
    display: Rc<Display>,
    surface: Surface,
    /// What is on screen: what the server reported, or what the user asked for since.
    shown: RefCell<Audio>,
    reported: RefCell<Audio>,
    /// The first report is no change.
    is_known: Cell<bool>,
    commands: mpsc::UnboundedSender<AudioCommand>,
    pictures: Rc<Pictures>,
    lag: Timer,
}

impl Sound {
    pub fn new(
        windows: &Windows,
        commands: mpsc::UnboundedSender<AudioCommand>,
        display: Rc<Display>,
        pictures: Rc<Pictures>,
    ) -> Result<Self> {
        let (panel, surface) =
            windows.create(panel::spec("deskmat-audio-panel", WIDTH), AudioPanel::new)?;
        Ok(Self {
            panel,
            display,
            surface,
            shown: RefCell::default(),
            reported: RefCell::default(),
            is_known: Cell::default(),
            commands,
            pictures,
            lag: Timer::default(),
        })
    }

    pub fn configure(&self, bar: BarPosition) {
        self.surface.update(|spec| spec.anchor = panel::anchor(bar));
    }

    /// Fit the panel to what it shows.
    pub fn fit(&self) {
        let height = self.panel.get_content_height().ceil() as u32;
        self.surface
            .update(|spec| spec.size.1 = height.clamp(1, MAX_HEIGHT));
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
        self.show_panel();
        self.fit();
        self.display.hide()?;
        self.panel.show()?;
        self.panel.invoke_take_focus();
        Ok(())
    }

    pub fn close(&self) -> Result<()> {
        self.panel.hide()?;
        Ok(())
    }

    /// The volume sound plays at, if there is a device to play on.
    pub fn volume(&self) -> Option<Volume> {
        self.shown.borrow().output().map(Volume::from)
    }

    /// The server reported `audio`.
    pub fn report(&self, audio: Audio) -> Result<()> {
        self.reported.replace(audio);
        if self.lag.running() {
            return Ok(());
        }
        self.catch_up()
    }

    /// Show what the server reported last.
    pub fn catch_up(&self) -> Result<()> {
        self.show(self.reported.borrow().clone())
    }

    pub fn change(&self, target: AudioTarget, change: AudioChange) -> Result<()> {
        let command = AudioCommand { target, change };
        // Without the service there are no devices either.
        let _ = self.commands.send(command);
        self.lag.start(TimerMode::SingleShot, LAG, || {
            shell::with(|shell| shell.finish(shell.sound.catch_up()));
        });
        // Shown at once: the next step starts from here, not from what the
        // server still has to report.
        let mut audio = self.shown.borrow().clone();
        audio.apply(&command);
        self.show(audio)
    }

    /// Make it louder or quieter by a step.
    pub fn step(&self, up: bool) -> Result<()> {
        let Some((target, volume, is_muted)) = self
            .shown
            .borrow()
            .output()
            .map(|output| (output.target, output.volume, output.is_muted))
        else {
            return Ok(());
        };
        if up && is_muted {
            self.change(target, AudioChange::Mute(false))?;
        }
        self.change(target, AudioChange::Volume(stepped(volume, STEP, up)))
    }

    /// Mute the output or the microphone in use, or have it sound again.
    pub fn toggle_mute(&self, kind: AudioKind) -> Result<()> {
        let device = {
            let audio = self.shown.borrow();
            match kind {
                AudioKind::Input => audio.input(),
                _ => audio.output(),
            }
            .map(|device| (device.target, device.is_muted))
        };
        match device {
            Some((target, is_muted)) => self.change(target, AudioChange::Mute(!is_muted)),
            None => Ok(()),
        }
    }

    /// Mute the item `target`, or have it sound again.
    pub fn toggle_item(&self, target: AudioTarget) -> Result<()> {
        let is_muted = {
            let audio = self.shown.borrow();
            [&audio.outputs, &audio.inputs, &audio.streams]
                .into_iter()
                .flatten()
                .find(|item| item.target == target)
                .map(|item| item.is_muted)
        };
        match is_muted {
            Some(is_muted) => self.change(target, AudioChange::Mute(!is_muted)),
            None => Ok(()),
        }
    }

    fn show(&self, audio: Audio) -> Result<()> {
        let before = self.shown.replace(audio);
        if self.is_open() {
            self.show_panel();
        }
        if self.is_known.replace(true) && !self.is_open() {
            self.show_changes(&before)?;
        }
        Ok(())
    }

    /// Show on the display how the devices in use differ from `before`.
    fn show_changes(&self, before: &Audio) -> Result<()> {
        let audio = self.shown.borrow();
        let changed = |now: Option<&AudioItem>, before: Option<&AudioItem>| match (now, before) {
            // Another device has another volume; that is no change of it.
            (Some(now), Some(before)) if now.target == before.target => {
                Volume::from(now) != Volume::from(before)
            }
            _ => false,
        };
        let (kind, item) = if changed(audio.output(), before.output()) {
            (LevelKind::Volume, audio.output())
        } else if changed(audio.input(), before.input()) {
            (LevelKind::Microphone, audio.input())
        } else {
            return Ok(());
        };
        let Some(item) = item else {
            return Ok(());
        };
        self.display.show(kind, item.volume, item.is_muted)
    }

    fn show_panel(&self) {
        let audio = self.shown.borrow();
        let panel = &self.panel;
        panel.set_has_output(audio.output().is_some());
        if let Some(output) = audio.output() {
            panel.set_output(self.level(output));
        }
        panel.set_has_input(audio.input().is_some());
        if let Some(input) = audio.input() {
            panel.set_input(self.level(input));
        }
        if let Some(model) = updated(&panel.get_outputs(), audio.outputs.iter().map(device)) {
            panel.set_outputs(model);
        }
        if let Some(model) = updated(&panel.get_inputs(), audio.inputs.iter().map(device)) {
            panel.set_inputs(model);
        }
        let streams = audio.streams.iter().map(|stream| self.level(stream));
        if let Some(model) = updated(&panel.get_streams(), streams) {
            panel.set_streams(model);
        }
    }

    fn level(&self, item: &AudioItem) -> LevelItem {
        let picture = item
            .icon
            .as_deref()
            .and_then(|name| self.pictures.icon(name));
        LevelItem {
            id: id(item.target),
            name: item.name.as_str().into(),
            detail: item.detail.as_str().into(),
            has_picture: picture.is_some(),
            picture: picture.unwrap_or_default(),
            volume: item.volume,
            is_muted: item.is_muted,
        }
    }
}

/// What the panel calls a target.
pub fn target(kind: AudioKind, id: i32) -> AudioTarget {
    let id = id as u32;
    match kind {
        AudioKind::Output => AudioTarget::Output(id),
        AudioKind::Input => AudioTarget::Input(id),
        AudioKind::Stream => AudioTarget::Stream(id),
    }
}

fn id(target: AudioTarget) -> i32 {
    let (AudioTarget::Output(id) | AudioTarget::Input(id) | AudioTarget::Stream(id)) = target;
    id as i32
}

fn device(item: &AudioItem) -> DeviceItem {
    DeviceItem {
        id: id(item.target),
        name: item.name.as_str().into(),
        is_default: item.is_default,
    }
}

/// Put `items` into `model`. Rows stay when only what they show changes, so
/// that a drag on one goes on; with another number of them, a new model.
fn updated<T: Clone + PartialEq + 'static>(
    model: &ModelRc<T>,
    items: impl Iterator<Item = T>,
) -> Option<ModelRc<T>> {
    let items: Vec<T> = items.collect();
    if model.row_count() != items.len() {
        return Some(ModelRc::new(VecModel::from(items)));
    }
    for (row, item) in items.into_iter().enumerate() {
        if model.row_data(row).as_ref() != Some(&item) {
            model.set_row_data(row, item);
        }
    }
    None
}
