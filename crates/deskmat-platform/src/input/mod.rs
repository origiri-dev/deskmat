//! Input handling and conversion between Wayland seats and Slint.

use slint::platform::{PointerEventButton, WindowEvent};
use slint::LogicalPosition;

/// Convert Wayland pointer button code to Slint PointerEventButton.
pub fn wayland_button_to_slint(button: u32) -> Option<PointerEventButton> {
    // Linux evdev button codes
    match button {
        0x110 => Some(PointerEventButton::Left),
        0x111 => Some(PointerEventButton::Right),
        0x112 => Some(PointerEventButton::Middle),
        _ => Some(PointerEventButton::Other),
    }
}

/// Create a Slint pointer press window event.
pub fn pointer_press_event(x: f32, y: f32, button: PointerEventButton) -> WindowEvent {
    WindowEvent::PointerPressed {
        position: LogicalPosition::new(x, y),
        button,
    }
}

/// Create a Slint pointer release window event.
pub fn pointer_release_event(x: f32, y: f32, button: PointerEventButton) -> WindowEvent {
    WindowEvent::PointerReleased {
        position: LogicalPosition::new(x, y),
        button,
    }
}

/// Create a Slint pointer moved window event.
pub fn pointer_moved_event(x: f32, y: f32) -> WindowEvent {
    WindowEvent::PointerMoved {
        position: LogicalPosition::new(x, y),
    }
}
