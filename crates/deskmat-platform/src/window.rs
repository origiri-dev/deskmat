//! The Slint window adapter behind every shell window.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use i_slint_core::InternalToken;
use i_slint_core::cursor::{MouseCursorHandling, MouseCursorInner};
use i_slint_core::input::{InternalKeyEvent, KeyEventType};
use i_slint_core::items::{BuiltInMouseCursor, InputType};
use i_slint_core::window::{InputMethodRequest, WindowAdapterInternal};
use slint::platform::software_renderer::{
    PhysicalRegion, PremultipliedRgbaColor, RepaintBufferType, SoftwareRenderer,
};
use slint::platform::{Renderer, WindowAdapter, WindowEvent};
use slint::{LogicalSize, PhysicalSize, PlatformError, Window};
use smithay_client_toolkit::seat::pointer::CursorIcon;

use crate::surface::Surface;

/// What the focused text field tells the input method.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TextField {
    pub password: bool,
    /// The text cursor in logical window coordinates: x, y, width, height.
    pub cursor: (i32, i32, i32, i32),
}

pub(crate) struct ShellWindow {
    window: Window,
    renderer: SoftwareRenderer,
    surface: Surface,
    size: Cell<PhysicalSize>,
    needs_redraw: Cell<bool>,
    pixels: RefCell<Vec<PremultipliedRgbaColor>>,
    cursor: Cell<CursorIcon>,
    text_field: Cell<Option<TextField>>,
}

impl ShellWindow {
    pub fn new(surface: Surface) -> Rc<Self> {
        Rc::new_cyclic(|weak: &Weak<Self>| Self {
            window: Window::new(weak.clone()),
            renderer: SoftwareRenderer::new_with_repaint_buffer_type(
                RepaintBufferType::ReusedBuffer,
            ),
            surface,
            size: Cell::default(),
            needs_redraw: Cell::default(),
            pixels: RefCell::default(),
            cursor: Cell::new(CursorIcon::Default),
            text_field: Cell::default(),
        })
    }

    pub fn cursor(&self) -> CursorIcon {
        self.cursor.get()
    }

    /// The text field that has the focus, if one does.
    pub fn text_field(&self) -> Option<TextField> {
        self.text_field.get()
    }

    pub fn dispatch(&self, event: WindowEvent) {
        if let Err(error) = self.window.dispatch_event_with_result(event) {
            tracing::warn!("Slint could not handle an event: {error}");
        }
    }

    /// Show the text the input method is composing; empty ends the composition.
    pub fn compose(&self, text: &str, selection: Option<std::ops::Range<i32>>) {
        self.dispatch(WindowEvent::internal(InternalKeyEvent {
            event_type: KeyEventType::UpdateComposition,
            preedit_text: text.into(),
            preedit_selection: selection,
            ..Default::default()
        }));
    }

    /// Enter the text the input method finished.
    pub fn commit_text(&self, text: &str) {
        let mut event = InternalKeyEvent {
            event_type: KeyEventType::CommitComposition,
            ..Default::default()
        };
        event.key_event.text = text.into();
        self.dispatch(WindowEvent::internal(event));
    }

    /// Take the size and scale the compositor decided.
    pub fn resize(&self, width: u32, height: u32, scale: f32) {
        let logical = LogicalSize::new(width as f32, height as f32);
        let physical = PhysicalSize::new(
            (width as f32 * scale).round() as u32,
            (height as f32 * scale).round() as u32,
        );
        if self.window.scale_factor() != scale {
            self.dispatch(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        } else if self.size.get() == physical {
            return;
        }
        self.size.set(physical);
        self.dispatch(WindowEvent::Resized { size: logical });
        self.repaint_all();
    }

    /// Forget what was painted, so the next frame paints everything.
    pub fn repaint_all(&self) {
        let size = self.size.get();
        let mut pixels = self.pixels.borrow_mut();
        pixels.clear();
        pixels.resize(
            size.width as usize * size.height as usize,
            PremultipliedRgbaColor::default(),
        );
        // Changing the type is what clears the renderer's memory of the last frame.
        self.renderer
            .set_repaint_buffer_type(RepaintBufferType::NewBuffer);
        self.renderer
            .set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
        self.needs_redraw.set(true);
    }

    pub fn needs_redraw(&self) -> bool {
        self.needs_redraw.get()
    }

    /// Paint what changed and pass the whole picture on with the changed region.
    pub fn paint(
        &self,
        present: impl FnOnce(PhysicalSize, &[PremultipliedRgbaColor], PhysicalRegion),
    ) {
        self.needs_redraw.set(false);
        let size = self.size.get();
        let mut pixels = self.pixels.borrow_mut();
        let changed = self.renderer.render(&mut pixels, size.width as usize);
        present(size, &pixels, changed);
    }
}

impl WindowAdapter for ShellWindow {
    fn window(&self) -> &Window {
        &self.window
    }

    fn size(&self) -> PhysicalSize {
        self.size.get()
    }

    fn renderer(&self) -> &dyn Renderer {
        &self.renderer
    }

    fn set_visible(&self, visible: bool) -> Result<(), PlatformError> {
        self.surface.0.shown.set(visible);
        Ok(())
    }

    fn request_redraw(&self) {
        self.needs_redraw.set(true);
    }

    fn internal(&self, _: InternalToken) -> Option<&dyn WindowAdapterInternal> {
        Some(self)
    }
}

impl WindowAdapterInternal for ShellWindow {
    fn set_mouse_cursor(&self, cursor: MouseCursorInner) -> MouseCursorHandling {
        self.cursor.set(match cursor {
            MouseCursorInner::BuiltIn(cursor) => cursor_icon(cursor),
            _ => CursorIcon::Default,
        });
        MouseCursorHandling::Platform
    }

    fn input_method_request(&self, request: InputMethodRequest) {
        match request {
            InputMethodRequest::Enable(field) | InputMethodRequest::Update(field) => {
                self.text_field.set(Some(TextField {
                    password: field.input_type == InputType::Password,
                    cursor: (
                        field.cursor_rect_origin.x as i32,
                        field.cursor_rect_origin.y as i32,
                        (field.cursor_rect_size.width as i32).max(1),
                        (field.cursor_rect_size.height as i32).max(1),
                    ),
                }));
            }
            InputMethodRequest::Disable => self.text_field.set(None),
            _ => {}
        }
    }
}

fn cursor_icon(cursor: BuiltInMouseCursor) -> CursorIcon {
    match cursor {
        BuiltInMouseCursor::Help => CursorIcon::Help,
        BuiltInMouseCursor::Pointer => CursorIcon::Pointer,
        BuiltInMouseCursor::Progress => CursorIcon::Progress,
        BuiltInMouseCursor::Wait => CursorIcon::Wait,
        BuiltInMouseCursor::Crosshair => CursorIcon::Crosshair,
        BuiltInMouseCursor::Text => CursorIcon::Text,
        BuiltInMouseCursor::Move => CursorIcon::Move,
        BuiltInMouseCursor::NotAllowed => CursorIcon::NotAllowed,
        BuiltInMouseCursor::Grab => CursorIcon::Grab,
        BuiltInMouseCursor::Grabbing => CursorIcon::Grabbing,
        BuiltInMouseCursor::EwResize => CursorIcon::EwResize,
        BuiltInMouseCursor::NsResize => CursorIcon::NsResize,
        _ => CursorIcon::Default,
    }
}
