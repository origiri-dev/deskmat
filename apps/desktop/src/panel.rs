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
        takes_pointer: true,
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

/// Where on a bar something is opened from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Place {
    pub output: String,
    /// The length of the bar, and of the gap at either end.
    pub length: f32,
    pub end_gap: i32,
    /// The middle of the button, from the beginning of the bar.
    pub middle: f32,
}

/// Put `spec` beside its button on the bar, as near as the screen allows.
pub fn beside(spec: &mut SurfaceSpec, bar: BarPosition, place: &Place) {
    let (width, height) = (spec.size.0 as f32, spec.size.1 as f32);
    let start = |size: f32| {
        let gap = GAP as f32;
        let screen = place.length + 2.0 * place.end_gap as f32;
        (place.end_gap as f32 + place.middle - size / 2.0)
            .min(screen - gap - size)
            .max(gap)
            .round() as i32
    };
    let margin = Margin {
        top: GAP,
        right: GAP,
        bottom: GAP,
        left: GAP,
    };
    (spec.anchor, spec.margin) = if bar.is_vertical() {
        let edge = match bar {
            BarPosition::Right => Anchor::RIGHT,
            _ => Anchor::LEFT,
        };
        let top = start(height);
        (edge | Anchor::TOP, Margin { top, ..margin })
    } else {
        let edge = match bar {
            BarPosition::Bottom => Anchor::BOTTOM,
            _ => Anchor::TOP,
        };
        let left = start(width);
        (edge | Anchor::LEFT, Margin { left, ..margin })
    };
}

/// The corner at the end of the bar that has the buttons.
pub fn anchor(bar: BarPosition) -> Anchor {
    match bar {
        BarPosition::Top => Anchor::TOP | Anchor::RIGHT,
        BarPosition::Bottom | BarPosition::Right => Anchor::BOTTOM | Anchor::RIGHT,
        BarPosition::Left => Anchor::BOTTOM | Anchor::LEFT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_below_its_button_and_stays_on_the_screen() {
        let at = |bar, middle| {
            let mut spec = corner("test", 200);
            spec.size.1 = 100;
            let place = Place {
                output: "A".into(),
                length: 1000.0,
                end_gap: 10,
                middle,
            };
            beside(&mut spec, bar, &place);
            (spec.anchor, spec.margin.left, spec.margin.top)
        };
        let top = Anchor::TOP | Anchor::LEFT;
        assert_eq!(at(BarPosition::Top, 500.0), (top, 410, GAP));
        assert_eq!(at(BarPosition::Top, 990.0), (top, 812, GAP));
        assert_eq!(at(BarPosition::Top, 5.0), (top, GAP, GAP));
        assert_eq!(
            at(BarPosition::Right, 500.0),
            (Anchor::TOP | Anchor::RIGHT, GAP, 460)
        );
    }
}
