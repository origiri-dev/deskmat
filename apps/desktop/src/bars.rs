//! The bars: one on every output, each showing the workspaces that are there.

use std::cell::RefCell;
use std::collections::BTreeMap;

use anyhow::Result;
use deskmat_core::config::{BarConfig, BarPosition};
use deskmat_core::events::Telemetry;
use deskmat_core::models::{BatteryState, Workspace};
use deskmat_platform::{
    Anchor, KeyboardInteractivity, Layer, Margin, Surface, SurfaceSpec, Windows,
};
use deskmat_ui::{BarState, MainBar, TaskItem, TrayIcon, WorkspaceItem};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::audio::Volume;
use crate::media::NowPlaying;
use crate::panel::{Place, side};
use crate::taskbar::Tasks;
use deskmat_core::clock::Moment;

/// What the bars show, kept for those that come later.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    pub now: Option<Moment>,
    pub calendar: Opened,
    pub telemetry: Telemetry,
    pub workspaces: Vec<Workspace>,
    pub tasks: Tasks,
    pub task_menu: Opened,
    pub tray: Vec<TrayIcon>,
    pub tray_menu: Opened,
    pub volume: Option<Volume>,
    pub sound: Opened,
    pub brightness: Option<u32>,
    pub brightness_panel: Opened,
    pub power: Opened,
    pub media: Option<NowPlaying>,
    pub media_panel: Opened,
    pub notification_count: usize,
    pub launcher: Opened,
    pub notifications: Opened,
}

/// Whether something a bar opens is open, and on which output.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Opened {
    #[default]
    No,
    /// On the output the compositor chose.
    Somewhere,
    On(String),
}

impl Opened {
    fn on(&self, output: &str) -> bool {
        match self {
            Self::No => false,
            Self::Somewhere => true,
            Self::On(name) => name == output,
        }
    }

    /// It is on an output that is not one of `outputs`.
    pub fn is_gone(&self, outputs: &[String]) -> bool {
        matches!(self, Self::On(name) if !outputs.contains(name))
    }
}

/// Whether and where `surface` is open.
pub fn opened(surface: &Surface) -> Opened {
    if !surface.is_shown() {
        return Opened::No;
    }
    match surface.output() {
        Some(output) => Opened::On(output),
        None => Opened::Somewhere,
    }
}

/// What a panel grows out of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Button {
    Sound,
    Brightness,
    Clock,
    Media,
    Notifications,
    /// One of many, with its middle there along the bar.
    At(f32),
}

struct Bar {
    window: MainBar,
    surface: Surface,
}

pub struct Bars {
    windows: Windows,
    /// By the name of their output.
    bars: RefCell<BTreeMap<String, Bar>>,
    config: RefCell<BarConfig>,
    shown: RefCell<Shown>,
}

impl Bars {
    pub fn new(windows: Windows, config: BarConfig) -> Self {
        Self {
            windows,
            bars: RefCell::default(),
            config: RefCell::new(config),
            shown: RefCell::default(),
        }
    }

    /// Have a bar on each of `outputs` and nowhere else. `prepare` gets each
    /// new one.
    pub fn put_on(&self, outputs: &[String], prepare: impl Fn(&MainBar, &str)) -> Result<()> {
        let mut bars = self.bars.borrow_mut();
        let gone: Vec<Bar> = bars
            .extract_if(.., |output, _| !outputs.contains(output))
            .map(|(_, bar)| bar)
            .collect();
        for bar in gone {
            // A shown window keeps its component.
            bar.window.hide()?;
        }
        for output in outputs {
            if bars.contains_key(output) {
                continue;
            }
            let config = self.config.borrow();
            let (window, surface) = self.windows.create(spec(&config, output), MainBar::new)?;
            prepare(&window, output);
            show_config(&window, &config);
            show_all(&window, output, &self.shown.borrow());
            window.show()?;
            bars.insert(output.clone(), Bar { window, surface });
        }
        Ok(())
    }

    pub fn configure(&self, config: &BarConfig) {
        self.config.replace(config.clone());
        for (output, bar) in self.bars.borrow().iter() {
            show_config(&bar.window, config);
            show_all(&bar.window, output, &self.shown.borrow());
            bar.surface.update(|old| *old = spec(config, output));
        }
    }

    /// Where `button` is on the bar of `output`, or of the output in use.
    pub fn place(&self, output: Option<&str>, button: Button) -> Option<Place> {
        let bars = self.bars.borrow();
        let shown = self.shown.borrow();
        let in_use = shown
            .workspaces
            .iter()
            .find(|workspace| workspace.is_in_use)
            .map(|workspace| workspace.monitor.as_str());
        let (output, bar) = output
            .or(in_use)
            .and_then(|output| bars.get_key_value(output))
            .or_else(|| bars.first_key_value())?;
        let state = bar.window.global::<BarState>();
        let middle = match button {
            Button::Sound => state.get_sound_middle(),
            Button::Brightness => state.get_brightness_middle(),
            Button::Clock => state.get_clock_middle(),
            Button::Media => state.get_media_middle(),
            Button::Notifications => state.get_notifications_middle(),
            Button::At(middle) => middle,
        };
        let window = bar.window.window();
        let size = window.size().to_logical(window.scale_factor());
        Some(Place {
            output: output.clone(),
            length: size.width.max(size.height),
            middle,
        })
    }

    /// Change what the bars show.
    pub fn update(&self, change: impl FnOnce(&mut Shown)) {
        let mut shown = self.shown.borrow().clone();
        change(&mut shown);
        if *self.shown.borrow() == shown {
            return;
        }
        for (output, bar) in self.bars.borrow().iter() {
            show_all(&bar.window, output, &shown);
        }
        self.shown.replace(shown);
    }
}

fn show_config(bar: &MainBar, config: &BarConfig) {
    let state = bar.global::<BarState>();
    state.set_side(side(config.position));
    state.set_has_edge_gap(config.edge_gap > 0);
    state.set_has_end_gap(config.end_gap > 0);
    state.set_ground_opacity(config.opacity.clamp(0.0, 1.0));
}

fn show_all(bar: &MainBar, output: &str, shown: &Shown) {
    // At the side of the screen there is room for two digits, hardly more.
    let vertical = bar.get_vertical();
    let state = bar.global::<BarState>();
    if let Some(now) = shown.now {
        let (date, time) = if vertical {
            (now.narrow_date(), now.narrow_time())
        } else {
            (now.date(), now.time())
        };
        state.set_date(date.into());
        state.set_time(time.into());
    }
    state.set_calendar_open(shown.calendar.on(output));
    let tray = shown.tray.iter().map(|icon| TrayIcon {
        is_open: icon.is_open && shown.tray_menu.on(output),
        ..icon.clone()
    });
    state.set_tray(rows(state.get_tray(), tray.collect()));
    state.set_has_sound(shown.volume.is_some());
    if let Some(volume) = shown.volume {
        state.set_volume_percent(volume.percent as i32);
        state.set_is_muted(volume.is_muted);
    }
    state.set_sound_open(shown.sound.on(output));
    state.set_has_brightness(shown.brightness.is_some());
    if let Some(percent) = shown.brightness {
        state.set_brightness_percent(percent as i32);
    }
    state.set_brightness_open(shown.brightness_panel.on(output));
    state.set_power_open(shown.power.on(output));
    let media = shown.media.as_ref();
    state.set_media_title(
        media
            .map(|media| media.title.as_str())
            .unwrap_or_default()
            .into(),
    );
    state.set_media_playing(media.is_some_and(|media| media.is_playing));
    state.set_media_open(shown.media_panel.on(output));
    state.set_notification_count(shown.notification_count as i32);
    state.set_launcher_open(shown.launcher.on(output));
    state.set_notifications_open(shown.notifications.on(output));

    let here: Vec<&Workspace> = shown
        .workspaces
        .iter()
        .filter(|workspace| workspace.monitor == output)
        .collect();
    let tasks = shown.tasks.on(output).iter().map(|task| TaskItem {
        is_open: task.is_open && shown.task_menu.on(output),
        ..task.clone()
    });
    state.set_tasks(rows(state.get_tasks(), tasks.collect()));
    let items: Vec<WorkspaceItem> = here.into_iter().map(WorkspaceItem::from).collect();
    state.set_workspaces(rows(state.get_workspaces(), items));

    let percent = |value: Option<f32>| {
        value
            .map(|value| format!("{value:.0}{}", if vertical { "" } else { "%" }))
            .unwrap_or_default()
            .into()
    };
    let Telemetry {
        battery,
        cpu,
        memory,
    } = &shown.telemetry;
    state.set_cpu(percent(cpu.as_ref().map(|cpu| cpu.total_usage_percentage)));
    state.set_memory(percent(
        memory.as_ref().map(|memory| memory.usage_percentage),
    ));
    state.set_battery(percent(battery.as_ref().map(|battery| battery.percentage)));
    state.set_battery_charging(
        battery
            .as_ref()
            .is_some_and(|battery| battery.state == BatteryState::Charging),
    );
}

/// `items` in the model that has `shown`, if it can be: a new one makes every
/// button anew, which would end a press or an animation on them.
pub fn rows<T: Clone + PartialEq + 'static>(shown: ModelRc<T>, items: Vec<T>) -> ModelRc<T> {
    if shown.row_count() != items.len() {
        return ModelRc::new(VecModel::from(items));
    }
    for (row, item) in items.into_iter().enumerate() {
        if shown.row_data(row).as_ref() != Some(&item) {
            shown.set_row_data(row, item);
        }
    }
    shown
}

fn spec(config: &BarConfig, output: &str) -> SurfaceSpec {
    let (edge, end) = (config.edge_gap, config.end_gap);
    let mut margin = Margin {
        top: end,
        right: end,
        bottom: end,
        left: end,
    };
    let anchor = match config.position {
        BarPosition::Top => {
            margin.top = edge;
            Anchor::TOP
        }
        BarPosition::Bottom => {
            margin.bottom = edge;
            Anchor::BOTTOM
        }
        BarPosition::Left => {
            margin.left = edge;
            Anchor::LEFT
        }
        BarPosition::Right => {
            margin.right = edge;
            Anchor::RIGHT
        }
    };
    let (ends, size) = if config.position.is_vertical() {
        (Anchor::TOP | Anchor::BOTTOM, (config.thickness, 0))
    } else {
        (Anchor::LEFT | Anchor::RIGHT, (0, config.thickness))
    };
    SurfaceSpec {
        namespace: "deskmat-bar",
        layer: Layer::Top,
        output: Some(output.to_string()),
        anchor: anchor | ends,
        size,
        margin,
        // The compositor adds the margin on the bar's own edge.
        exclusive_zone: if config.exclusive_zone {
            config.thickness as i32 + config.window_gap
        } else {
            0
        },
        keyboard: KeyboardInteractivity::None,
        takes_pointer: true,
        closes_on_outside_press: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gaps_turn_with_the_bar() {
        let at = |position| {
            let config = BarConfig {
                position,
                thickness: 40,
                edge_gap: 1,
                end_gap: 2,
                window_gap: 3,
                ..BarConfig::default()
            };
            spec(&config, "A")
        };
        let left = at(BarPosition::Left);
        assert_eq!(left.size, (40, 0));
        assert_eq!(left.anchor, Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM);
        assert_eq!(
            (left.margin.left, left.margin.top, left.margin.bottom),
            (1, 2, 2)
        );
        let bottom = at(BarPosition::Bottom);
        assert_eq!(bottom.size, (0, 40));
        assert_eq!((bottom.margin.bottom, bottom.margin.left), (1, 2));
        assert_eq!(bottom.exclusive_zone, 43);
    }
}
