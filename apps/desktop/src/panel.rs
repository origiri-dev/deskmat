//! The panels that grow out of the bar, beside its buttons.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use anyhow::Result;
use deskmat_core::config::{BarConfig, BarPosition};
use deskmat_platform::Windows;
use deskmat_platform::{Anchor, KeyboardInteractivity, Layer, Margin, Surface, SurfaceSpec};
use deskmat_ui::{
    AudioPanel, BarSide, BrightnessPanel, CalendarPanel, MediaPanel, MenuWindow, NotificationPanel,
    PanelState,
};
use slint::{ComponentHandle, PlatformError, Timer, TimerMode};

use crate::bars::{Opened, opened};

/// Between something in a corner and the edges of the screen or the bar.
const GAP: i32 = 8;

/// The surface of something in a corner of the screen, `width` wide and as
/// high as what it shows.
pub fn corner(namespace: &'static str, width: u32) -> SurfaceSpec {
    SurfaceSpec {
        namespace,
        layer: Layer::Overlay,
        output: None,
        anchor: Anchor::TOP | Anchor::RIGHT,
        size: (width, 1),
        margin: Margin {
            top: GAP,
            right: GAP,
            bottom: GAP,
            left: GAP,
        },
        exclusive_zone: 0,
        keyboard: KeyboardInteractivity::None,
        takes_pointer: true,
        closes_on_outside_press: false,
    }
}

/// The surface of what has the keyboard until it is closed.
pub fn spec(namespace: &'static str, width: u32) -> SurfaceSpec {
    SurfaceSpec {
        keyboard: KeyboardInteractivity::Exclusive,
        closes_on_outside_press: true,
        ..corner(namespace, width)
    }
}

pub fn side(bar: BarPosition) -> BarSide {
    match bar {
        BarPosition::Top => BarSide::Top,
        BarPosition::Bottom => BarSide::Bottom,
        BarPosition::Left => BarSide::Left,
        BarPosition::Right => BarSide::Right,
    }
}

/// Where on a bar something is opened from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Place {
    pub output: String,
    /// The length of the bar.
    pub length: f32,
    /// The middle of the button, from the beginning of the bar.
    pub middle: f32,
}

/// How a panel is shaped, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub content: (f32, f32),
    /// How much of it lies over the line of the bar.
    pub edge: f32,
    /// What the bends beside it take, which is also the corner of the bar.
    pub bend: f32,
}

/// A window that is an `AttachedPanel`.
pub trait Attached: ComponentHandle + 'static {
    /// The width and the height of what is in it.
    fn content(&self) -> (f32, f32);
    fn state(&self) -> PanelState<'_>;
}

macro_rules! attached {
    ($($window:ty),* $(,)?) => {
        $(impl Attached for $window {
            fn content(&self) -> (f32, f32) {
                (self.get_content_width(), self.get_content_height())
            }

            fn state(&self) -> PanelState<'_> {
                self.global()
            }
        })*
    };
}
attached!(
    AudioPanel,
    BrightnessPanel,
    CalendarPanel,
    MediaPanel,
    MenuWindow,
    NotificationPanel,
);

/// A panel and its surface.
pub struct Panel<W> {
    pub window: W,
    surface: Surface,
    bar: RefCell<BarConfig>,
    place: RefCell<Place>,
    is_open: Cell<bool>,
    /// Runs while it goes back into the bar.
    leaving: Timer,
}

impl<W: Attached> Panel<W> {
    pub fn new(
        windows: &Windows,
        namespace: &'static str,
        new: impl FnOnce() -> Result<W, PlatformError>,
    ) -> Result<Self> {
        // How large it is shows once it has something to show.
        let (window, surface) = windows.create(spec(namespace, 1), new)?;
        Ok(Self {
            window,
            surface,
            bar: RefCell::default(),
            place: RefCell::default(),
            is_open: Cell::default(),
            leaving: Timer::default(),
        })
    }

    pub fn configure(&self, bar: &BarConfig) {
        self.bar.replace(bar.clone());
        let state = self.window.state();
        state.set_side(side(bar.position));
        state.set_ground_opacity(bar.opacity.clamp(0.0, 1.0));
        self.fit();
    }

    /// Fit the surface to what it shows, beside its button.
    pub fn fit(&self) {
        let state = self.window.state();
        let shape = Shape {
            content: self.window.content(),
            edge: state.get_edge(),
            bend: state.get_bend(),
        };
        self.surface.update(|spec| {
            attach(spec, &self.bar.borrow(), &self.place.borrow(), shape);
        });
    }

    pub fn opened(&self) -> Opened {
        if self.is_open() {
            opened(&self.surface)
        } else {
            Opened::No
        }
    }

    /// Whether the user has it open: not while it is on its way back.
    pub fn is_open(&self) -> bool {
        self.is_open.get()
    }

    pub fn open(&self, place: Place) -> Result<()> {
        self.leaving.stop();
        self.is_open.set(true);
        self.place.replace(place);
        self.surface
            .update(|spec| spec.keyboard = KeyboardInteractivity::Exclusive);
        self.fit();
        self.window.state().set_is_open(true);
        self.window.show()?;
        Ok(())
    }

    pub fn close(&self) -> Result<()> {
        if !self.is_open.replace(false) {
            return Ok(());
        }
        let state = self.window.state();
        state.set_is_open(false);
        // The keyboard goes back at once.
        self.surface
            .update(|spec| spec.keyboard = KeyboardInteractivity::None);
        let pace = Duration::from_millis(state.get_pace().max(0) as u64);
        if pace.is_zero() {
            self.window.hide()?;
            return Ok(());
        }
        let window = self.window.as_weak();
        self.leaving.start(TimerMode::SingleShot, pace, move || {
            if let Some(window) = window.upgrade()
                && let Err(error) = window.hide()
            {
                tracing::error!("Failed to hide a panel: {error}");
            }
        });
        Ok(())
    }
}

/// Put `spec` against the bar, with its middle as near to that of its button
/// as the ends of the bar allow.
fn attach(spec: &mut SurfaceSpec, bar: &BarConfig, place: &Place, shape: Shape) {
    let (mut width, mut height) = shape.content;
    if bar.position.is_vertical() {
        width += shape.edge;
        height += shape.bend * 2.0;
    } else {
        width += shape.bend * 2.0;
        height += shape.edge;
    }
    spec.output = Some(place.output.clone());
    spec.size = ((width.ceil() as u32).max(1), (height.ceil() as u32).max(1));
    let along = |size: f32| {
        // It cannot grow out of the corners the bar has when it floats.
        let corner = if bar.end_gap > 0 { shape.bend } else { 0.0 };
        let first = bar.end_gap as f32 + corner;
        let last = bar.end_gap as f32 + place.length - corner - size;
        (bar.end_gap as f32 + place.middle - size / 2.0)
            .min(last)
            .max(first)
            .round() as i32
    };
    // The compositor keeps the surface off the space the bar reserves, which
    // is more than the bar.
    let beyond = if bar.exclusive_zone {
        -bar.window_gap
    } else {
        bar.edge_gap + bar.thickness as i32
    };
    let across = beyond - shape.edge.round() as i32;
    let mut margin = Margin::default();
    let edge = match bar.position {
        BarPosition::Top => {
            margin.top = across;
            Anchor::TOP
        }
        BarPosition::Bottom => {
            margin.bottom = across;
            Anchor::BOTTOM
        }
        BarPosition::Left => {
            margin.left = across;
            Anchor::LEFT
        }
        BarPosition::Right => {
            margin.right = across;
            Anchor::RIGHT
        }
    };
    let start = if bar.position.is_vertical() {
        margin.top = along(height);
        Anchor::TOP
    } else {
        margin.left = along(width);
        Anchor::LEFT
    };
    spec.anchor = edge | start;
    spec.margin = margin;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attached(bar: &BarConfig, middle: f32) -> (Anchor, Margin) {
        let mut spec = corner("test", 1);
        let place = Place {
            output: "A".into(),
            length: 1000.0,
            middle,
        };
        let shape = Shape {
            content: (176.0, 98.0),
            edge: 2.0,
            bend: 12.0,
        };
        attach(&mut spec, bar, &place, shape);
        let vertical = bar.position.is_vertical();
        assert_eq!(spec.size, if vertical { (178, 122) } else { (200, 100) });
        (spec.anchor, spec.margin)
    }

    #[test]
    fn it_lies_over_the_line_of_the_bar_beside_its_button() {
        let bar = BarConfig::default();
        let (anchor, margin) = attached(&bar, 500.0);
        assert_eq!(anchor, Anchor::TOP | Anchor::LEFT);
        assert_eq!((margin.top, margin.left), (-2, 400));
        // A bar from end to end has room for it up to the very end.
        assert_eq!(attached(&bar, 990.0).1.left, 800);
        assert_eq!(attached(&bar, 5.0).1.left, 0);

        let right = BarConfig {
            position: BarPosition::Right,
            window_gap: 6,
            ..BarConfig::default()
        };
        let (anchor, margin) = attached(&right, 500.0);
        assert_eq!(anchor, Anchor::TOP | Anchor::RIGHT);
        assert_eq!((margin.right, margin.top), (-8, 439));
    }

    #[test]
    fn it_stays_off_the_corners_of_a_floating_bar() {
        let bar = BarConfig {
            edge_gap: 5,
            end_gap: 10,
            exclusive_zone: false,
            ..BarConfig::default()
        };
        assert_eq!(attached(&bar, 5.0).1.left, 22);
        assert_eq!(attached(&bar, 995.0).1.left, 798);
        assert_eq!(attached(&bar, 500.0).1.top, 5 + 40 - 2);
    }
}
