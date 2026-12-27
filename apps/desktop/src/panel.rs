//! The panels opened from the bar, beside its buttons.

use deskmat_core::config::BarPosition;
use deskmat_platform::{Anchor, KeyboardInteractivity, Layer, Margin, SurfaceSpec};

/// Between a panel and the edges of the screen or the bar.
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
        closes_on_outside_press: false,
    }
}

/// The surface of a panel: a corner that has the keyboard until it is closed.
pub fn spec(namespace: &'static str, width: u32) -> SurfaceSpec {
    SurfaceSpec {
        keyboard: KeyboardInteractivity::Exclusive,
        closes_on_outside_press: true,
        ..corner(namespace, width)
    }
}

/// The corner at the end of the bar that has the buttons.
pub fn anchor(bar: BarPosition) -> Anchor {
    match bar {
        BarPosition::Top => Anchor::TOP | Anchor::RIGHT,
        BarPosition::Bottom | BarPosition::Right => Anchor::BOTTOM | Anchor::RIGHT,
        BarPosition::Left => Anchor::BOTTOM | Anchor::LEFT,
    }
}
