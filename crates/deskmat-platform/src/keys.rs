//! Wayland pointer buttons and keysyms in Slint's terms.

use slint::SharedString;
use slint::platform::{Key, PointerEventButton};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};

/// Map a Linux evdev button code to a Slint button.
pub fn pointer_button(button: u32) -> PointerEventButton {
    match button {
        0x110 => PointerEventButton::Left,
        0x111 => PointerEventButton::Right,
        0x112 => PointerEventButton::Middle,
        0x113 => PointerEventButton::Back,
        0x114 => PointerEventButton::Forward,
        _ => PointerEventButton::Other,
    }
}

/// The text Slint expects for a key event, or `None` for a key it has no use for.
pub fn key_text(event: &KeyEvent) -> Option<SharedString> {
    text(event.keysym, event.utf8.as_deref())
}

fn text(keysym: Keysym, utf8: Option<&str>) -> Option<SharedString> {
    let key = match keysym {
        Keysym::Escape => Key::Escape,
        Keysym::Return | Keysym::KP_Enter => Key::Return,
        Keysym::BackSpace => Key::Backspace,
        Keysym::Delete | Keysym::KP_Delete => Key::Delete,
        Keysym::Tab => Key::Tab,
        Keysym::ISO_Left_Tab => Key::Backtab,
        Keysym::Left | Keysym::KP_Left => Key::LeftArrow,
        Keysym::Right | Keysym::KP_Right => Key::RightArrow,
        Keysym::Up | Keysym::KP_Up => Key::UpArrow,
        Keysym::Down | Keysym::KP_Down => Key::DownArrow,
        Keysym::Home | Keysym::KP_Home => Key::Home,
        Keysym::End | Keysym::KP_End => Key::End,
        Keysym::Page_Up | Keysym::KP_Page_Up => Key::PageUp,
        Keysym::Page_Down | Keysym::KP_Page_Down => Key::PageDown,
        // Slint follows the modifiers through their own presses and releases.
        Keysym::Shift_L => Key::Shift,
        Keysym::Shift_R => Key::ShiftR,
        Keysym::Control_L => Key::Control,
        Keysym::Control_R => Key::ControlR,
        Keysym::Alt_L | Keysym::Alt_R => Key::Alt,
        Keysym::ISO_Level3_Shift => Key::AltGr,
        Keysym::Super_L => Key::Meta,
        Keysym::Super_R => Key::MetaR,
        _ => {
            // With Control held the text is a control character; the keysym
            // still says which letter it was.
            return utf8
                .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
                .map(SharedString::from)
                .or_else(|| {
                    keysym
                        .key_char()
                        .filter(|c| !c.is_control())
                        .map(Into::into)
                });
        }
    };
    Some(key.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_map_to_slint() {
        assert_eq!(pointer_button(0x110), PointerEventButton::Left);
        assert_eq!(pointer_button(0x112), PointerEventButton::Middle);
        assert_eq!(pointer_button(0x999), PointerEventButton::Other);
    }

    #[test]
    fn named_keys_win_over_their_text() {
        assert_eq!(text(Keysym::Return, Some("\r")), Some(Key::Return.into()));
        assert_eq!(text(Keysym::Escape, None), Some(Key::Escape.into()));
        assert_eq!(text(Keysym::Control_L, None), Some(Key::Control.into()));
    }

    #[test]
    fn letters_keep_their_name_while_control_is_held() {
        assert_eq!(text(Keysym::a, Some("a")), Some("a".into()));
        assert_eq!(text(Keysym::a, Some("\u{1}")), Some("a".into()));
    }
}
