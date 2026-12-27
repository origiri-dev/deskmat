//! Input methods, through `zwp_text_input_v3`.

use smithay_client_toolkit::reexports::client::globals::GlobalList;
use smithay_client_toolkit::reexports::client::protocol::{wl_seat::WlSeat, wl_surface::WlSurface};
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{self, ContentHint, ContentPurpose, ZwpTextInputV3},
};

use crate::state::ShellState;
use crate::window::TextField;

/// What the compositor sends before it says the change is complete.
#[derive(Default)]
struct Pending {
    preedit: Option<(String, i32, i32)>,
    commit: Option<String>,
}

pub(crate) struct TextInput {
    manager: Option<ZwpTextInputManagerV3>,
    input: Option<ZwpTextInputV3>,
    /// The surface the input method works on.
    surface: Option<WlSurface>,
    /// The field the input method was last told about.
    told: Option<TextField>,
    composing: bool,
    pending: Pending,
}

impl TextInput {
    pub fn bind(globals: &GlobalList, qh: &QueueHandle<ShellState>) -> Self {
        Self {
            manager: globals.bind(qh, 1..=1, ()).ok(),
            input: None,
            surface: None,
            told: None,
            composing: false,
            pending: Pending::default(),
        }
    }

    pub fn attach(&mut self, seat: &WlSeat, qh: &QueueHandle<ShellState>) {
        if self.input.is_none() {
            self.input = self
                .manager
                .as_ref()
                .map(|manager| manager.get_text_input(seat, qh, ()));
        }
    }

    pub fn surface(&self) -> Option<&WlSurface> {
        self.surface.as_ref()
    }

    /// Tell the input method which field has the focus now.
    pub fn sync(&mut self, field: Option<TextField>) {
        let field = field.filter(|_| self.surface.is_some());
        if field == self.told {
            return;
        }
        let Some(input) = &self.input else { return };
        match field {
            Some(field) => {
                if self.told.is_none() {
                    input.enable();
                }
                let purpose = if field.password {
                    ContentPurpose::Password
                } else {
                    ContentPurpose::Normal
                };
                input.set_content_type(ContentHint::None, purpose);
                let (x, y, width, height) = field.cursor;
                input.set_cursor_rectangle(x, y, width, height);
            }
            None => input.disable(),
        }
        input.commit();
        self.told = field;
    }
}

impl Dispatch<ZwpTextInputV3, ()> for ShellState {
    fn event(
        state: &mut Self,
        _: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_text_input_v3::Event;
        match event {
            Event::Enter { surface } => {
                state.text_input.surface = Some(surface);
                state.text_input.told = None;
            }
            Event::Leave { surface } => {
                if std::mem::take(&mut state.text_input.composing)
                    && let Some(window) = state.window_on(&surface)
                {
                    window.compose("", None);
                }
                state.text_input.surface = None;
                state.text_input.told = None;
                state.text_input.pending = Pending::default();
            }
            Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                state.text_input.pending.preedit =
                    text.map(|text| (text, cursor_begin, cursor_end));
            }
            Event::CommitString { text } => state.text_input.pending.commit = text,
            Event::Done { .. } => {
                let pending = std::mem::take(&mut state.text_input.pending);
                let was_composing = state.text_input.composing;
                let preedit = pending.preedit.filter(|(text, ..)| !text.is_empty());
                state.text_input.composing = preedit.is_some();
                let Some(window) = state
                    .text_input
                    .surface
                    .clone()
                    .and_then(|surface| state.window_on(&surface))
                else {
                    return;
                };
                if let Some(text) = pending.commit.filter(|text| !text.is_empty()) {
                    window.commit_text(&text);
                }
                match preedit {
                    Some((text, begin, end)) => {
                        // A negative cursor hides it.
                        window.compose(&text, (begin >= 0 && end >= 0).then_some(begin..end));
                    }
                    None if was_composing => window.compose("", None),
                    None => {}
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwpTextInputManagerV3, ()> for ShellState {
    fn event(
        _: &mut Self,
        _: &ZwpTextInputManagerV3,
        _: <ZwpTextInputManagerV3 as smithay_client_toolkit::reexports::client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
