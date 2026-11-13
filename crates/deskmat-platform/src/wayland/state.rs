//! Wayland SCTK application state and multi-surface event handler implementations.

use std::collections::HashMap;
use std::rc::Rc;

use slint::platform::{Key, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{LogicalPosition, SharedString};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::wlr_layer::{LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
    shell::WaylandSurface,
    shm::{Shm, ShmHandler},
};
use tracing::{debug, info};
use wayland_client::{
    backend::ObjectId,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface},
    Connection, Proxy, QueueHandle,
};

/// Per-surface configure state tracked from `zwlr_layer_surface_v1.configure`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SurfaceConfigureState {
    pub width: u32,
    pub height: u32,
    pub configured: bool,
    pub closed: bool,
}

/// Root state struct for Smithay Client Toolkit event handling.
pub struct DeskmatWaylandState {
    pub registry_state: RegistryState,
    pub compositor_state: CompositorState,
    pub output_state: OutputState,
    pub seat_state: SeatState,
    pub layer_shell: LayerShell,
    pub shm: Shm,
    pub pointer: Option<wl_pointer::WlPointer>,
    pub keyboard: Option<wl_keyboard::WlKeyboard>,
    pub keyboard_focus: Option<ObjectId>,
    pub windows: HashMap<ObjectId, Rc<dyn WindowAdapter>>,
    pub surface_states: HashMap<ObjectId, SurfaceConfigureState>,
    pub running: bool,
    pub scale_factor: i32,
}

impl DeskmatWaylandState {
    pub fn new(
        registry_state: RegistryState,
        compositor_state: CompositorState,
        output_state: OutputState,
        seat_state: SeatState,
        layer_shell: LayerShell,
        shm: Shm,
    ) -> Self {
        Self {
            registry_state,
            compositor_state,
            output_state,
            seat_state,
            layer_shell,
            shm,
            pointer: None,
            keyboard: None,
            keyboard_focus: None,
            windows: HashMap::new(),
            surface_states: HashMap::new(),
            running: true,
            scale_factor: 1,
        }
    }

    /// Register a Slint [`WindowAdapter`] for events targeting `surface_id`.
    pub fn register_window(&mut self, surface_id: ObjectId, adapter: Rc<dyn WindowAdapter>) {
        self.surface_states.entry(surface_id.clone()).or_default();
        self.windows.insert(surface_id, adapter);
    }

    /// Convenience accessor for a surface's configure state.
    pub fn configure_state(&self, surface_id: &ObjectId) -> Option<SurfaceConfigureState> {
        self.surface_states.get(surface_id).copied()
    }
}

/// Map a Linux evdev button code to a Slint [`PointerEventButton`].
pub fn map_pointer_button(button: u32) -> PointerEventButton {
    match button {
        0x110 => PointerEventButton::Left,
        0x111 => PointerEventButton::Right,
        0x112 => PointerEventButton::Middle,
        _ => PointerEventButton::Other,
    }
}

/// Convert an xkb keysym / UTF-8 text pair into the `text` payload expected by Slint key events.
pub fn map_key_text(keysym: Keysym, utf8: Option<&str>) -> Option<SharedString> {
    match keysym {
        Keysym::Escape => Some(Key::Escape.into()),
        Keysym::Return | Keysym::KP_Enter => Some(Key::Return.into()),
        Keysym::BackSpace => Some(Key::Backspace.into()),
        Keysym::Delete | Keysym::KP_Delete => Some(Key::Delete.into()),
        Keysym::Tab => Some(Key::Tab.into()),
        Keysym::ISO_Left_Tab => Some(Key::Backtab.into()),
        Keysym::Left | Keysym::KP_Left => Some(Key::LeftArrow.into()),
        Keysym::Right | Keysym::KP_Right => Some(Key::RightArrow.into()),
        Keysym::Up | Keysym::KP_Up => Some(Key::UpArrow.into()),
        Keysym::Down | Keysym::KP_Down => Some(Key::DownArrow.into()),
        Keysym::Home | Keysym::KP_Home => Some(Key::Home.into()),
        Keysym::End | Keysym::KP_End => Some(Key::End.into()),
        Keysym::Page_Up | Keysym::KP_Page_Up => Some(Key::PageUp.into()),
        Keysym::Page_Down | Keysym::KP_Page_Down => Some(Key::PageDown.into()),
        _ => utf8
            .filter(|s| !s.is_empty() && !s.chars().all(|c| c.is_control()))
            .map(SharedString::from),
    }
}

impl CompositorHandler for DeskmatWaylandState {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        debug!("Wayland surface scale factor changed: {new_factor}");
        self.scale_factor = new_factor;
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for DeskmatWaylandState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }
}

impl LayerShellHandler for DeskmatWaylandState {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        let id = layer.wl_surface().id();
        info!("Layer surface closed by compositor: {id:?}");
        if let Some(st) = self.surface_states.get_mut(&id) {
            st.closed = true;
        }
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let id = layer.wl_surface().id();
        let entry = self.surface_states.entry(id).or_default();
        let (w, h) = configure.new_size;
        if w > 0 {
            entry.width = w;
        }
        if h > 0 {
            entry.height = h;
        }
        entry.configured = true;
    }
}

impl SeatHandler for DeskmatWaylandState {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _seat: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            let pointer = self.seat_state.get_pointer(qh, &seat).ok();
            self.pointer = pointer;
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            let keyboard = self.seat_state.get_keyboard(qh, &seat, None).ok();
            self.keyboard = keyboard;
        }
    }

    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            if let Some(pointer) = self.pointer.take() {
                pointer.release();
            }
        }
        if capability == Capability::Keyboard {
            if let Some(keyboard) = self.keyboard.take() {
                keyboard.release();
            }
            self.keyboard_focus = None;
        }
    }

    fn remove_seat(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _seat: wl_seat::WlSeat,
    ) {
    }
}

impl PointerHandler for DeskmatWaylandState {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            let surface_id = event.surface.id();
            let Some(adapter) = self.windows.get(&surface_id) else {
                continue;
            };
            let (x, y) = event.position;
            let logical_pos = LogicalPosition::new(x as f32, y as f32);

            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    adapter.window().dispatch_event(WindowEvent::PointerMoved {
                        position: logical_pos,
                    });
                }
                PointerEventKind::Press { button, .. } => {
                    adapter
                        .window()
                        .dispatch_event(WindowEvent::PointerPressed {
                            position: logical_pos,
                            button: map_pointer_button(button),
                        });
                }
                PointerEventKind::Release { button, .. } => {
                    adapter
                        .window()
                        .dispatch_event(WindowEvent::PointerReleased {
                            position: logical_pos,
                            button: map_pointer_button(button),
                        });
                }
                PointerEventKind::Leave { .. } => {
                    adapter.window().dispatch_event(WindowEvent::PointerExited);
                }
                PointerEventKind::Axis { .. } => {}
            }
        }
    }
}

impl KeyboardHandler for DeskmatWaylandState {
    fn enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _serial: u32,
        _raw: &[u32],
        _keysyms: &[Keysym],
    ) {
        self.keyboard_focus = Some(surface.id());
    }

    fn leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _serial: u32,
    ) {
        let id = surface.id();
        if self.keyboard_focus.as_ref() == Some(&id) {
            self.keyboard_focus = None;
        }
    }

    fn press_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        let Some(focus_id) = self.keyboard_focus.as_ref() else {
            return;
        };
        let Some(adapter) = self.windows.get(focus_id) else {
            return;
        };
        if let Some(text) = map_key_text(event.keysym, event.utf8.as_deref()) {
            adapter
                .window()
                .dispatch_event(WindowEvent::KeyPressed { text });
        }
    }

    fn release_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        let Some(focus_id) = self.keyboard_focus.as_ref() else {
            return;
        };
        let Some(adapter) = self.windows.get(focus_id) else {
            return;
        };
        if let Some(text) = map_key_text(event.keysym, event.utf8.as_deref()) {
            adapter
                .window()
                .dispatch_event(WindowEvent::KeyReleased { text });
        }
    }

    fn update_modifiers(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        _modifiers: Modifiers,
        _layout: u32,
    ) {
    }
}

impl ShmHandler for DeskmatWaylandState {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for DeskmatWaylandState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_compositor!(DeskmatWaylandState);
smithay_client_toolkit::delegate_output!(DeskmatWaylandState);
smithay_client_toolkit::delegate_seat!(DeskmatWaylandState);
smithay_client_toolkit::delegate_pointer!(DeskmatWaylandState);
smithay_client_toolkit::delegate_keyboard!(DeskmatWaylandState);
smithay_client_toolkit::delegate_layer!(DeskmatWaylandState);
smithay_client_toolkit::delegate_shm!(DeskmatWaylandState);
smithay_client_toolkit::delegate_registry!(DeskmatWaylandState);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_pointer_button_maps_standard_codes() {
        assert_eq!(map_pointer_button(0x110), PointerEventButton::Left);
        assert_eq!(map_pointer_button(0x111), PointerEventButton::Right);
        assert_eq!(map_pointer_button(0x112), PointerEventButton::Middle);
        assert_eq!(map_pointer_button(0x999), PointerEventButton::Other);
    }

    #[test]
    fn map_key_text_handles_special_and_printable_keys() {
        assert_eq!(
            map_key_text(Keysym::Escape, None),
            Some(SharedString::from(Key::Escape))
        );
        assert_eq!(
            map_key_text(Keysym::Return, Some("\r")),
            Some(SharedString::from(Key::Return))
        );
        assert_eq!(
            map_key_text(Keysym::BackSpace, Some("\x08")),
            Some(SharedString::from(Key::Backspace))
        );
        assert_eq!(
            map_key_text(Keysym::a, Some("a")),
            Some(SharedString::from("a"))
        );
        assert_eq!(map_key_text(Keysym::Control_L, None), None);
    }
}
