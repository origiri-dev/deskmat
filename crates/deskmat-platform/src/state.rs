//! Wayland state: carries windows to their surfaces and input to the windows.

use std::rc::Rc;

use anyhow::{Context, Result};
use calloop::LoopHandle;
use slint::platform::WindowEvent;
use slint::platform::software_renderer::PremultipliedRgbaColor;
use slint::{LogicalPosition, SharedString};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::GlobalList;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_keyboard::WlKeyboard,
    wl_output::{self, WlOutput},
    wl_pointer::WlPointer,
    wl_seat::WlSeat,
    wl_shm,
    wl_surface::WlSurface,
};
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::registry_handlers;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers};
use smithay_client_toolkit::seat::pointer::{
    AxisScroll, CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec,
    ThemedPointer,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::session_lock::{
    SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
    SessionLockSurfaceConfigure,
};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::{self, WpFractionalScaleManagerV1},
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::{self, WpViewport},
    wp_viewporter::{self, WpViewporter},
};

use crate::keys::{key_text, pointer_button};
use crate::surface::{Kind, Surface, SurfaceSpec};
use crate::text_input::TextInput;
use crate::window::ShellWindow;

/// Logical pixels one notch of a scroll wheel moves.
const WHEEL_STEP: f64 = 48.0;

pub(crate) struct ShellState {
    conn: Connection,
    qh: QueueHandle<ShellState>,
    event_loop: LoopHandle<'static, ShellState>,

    registry: RegistryState,
    compositor: CompositorState,
    outputs: OutputState,
    outputs_changed: bool,
    seats: SeatState,
    layer_shell: LayerShell,
    session_lock: SessionLockState,
    lock: Locking,
    shm: Shm,
    pool: SlotPool,
    scaling: Option<Scaling>,

    windows: Vec<Managed>,

    pointer: Option<ThemedPointer>,
    pointer_on: Option<WlSurface>,
    cursor: Option<CursorIcon>,
    keyboard: Option<WlKeyboard>,
    keyboard_on: Option<WlSurface>,
    /// Keys Slint was told are down.
    held: Vec<SharedString>,
    pub text_input: TextInput,
}

/// How far locking the session is.
#[derive(Debug, Default)]
pub(crate) enum Locking {
    #[default]
    No,
    /// Asked for; the compositor may still refuse.
    Asked(SessionLock),
    Locked(SessionLock),
    /// The compositor refused, or took the lock away.
    Refused,
}

impl Locking {
    fn session(&self) -> Option<&SessionLock> {
        match self {
            Self::Asked(lock) | Self::Locked(lock) => Some(lock),
            Self::No | Self::Refused => None,
        }
    }
}

/// Fractional scaling draws a buffer of any size and has the compositor fit it.
struct Scaling {
    viewporter: WpViewporter,
    manager: WpFractionalScaleManagerV1,
}

struct Managed {
    window: Rc<ShellWindow>,
    surface: Surface,
    live: Option<Live>,
}

/// What exists on the compositor while a window is shown.
struct Live {
    /// Covers the output below the window to notice presses outside of it.
    outside: Option<Outside>,
    on: On,
    viewport: Option<WpViewport>,
    fractional: Option<WpFractionalScaleV1>,
    size: (u32, u32),
    scale: f32,
    configured: bool,
    /// The compositor has not shown the last frame yet.
    frame_pending: bool,
    closed: bool,
}

/// What a window is on.
enum On {
    Layer(LayerSurface, SurfaceSpec),
    /// The output it covers, and is gone with.
    Lock(SessionLockSurface, WlOutput),
}

impl On {
    fn wl_surface(&self) -> &WlSurface {
        match self {
            Self::Layer(layer, _) => layer.wl_surface(),
            Self::Lock(lock, _) => lock.wl_surface(),
        }
    }
}

struct Outside {
    layer: LayerSurface,
    viewport: WpViewport,
}

impl Drop for Live {
    fn drop(&mut self) {
        // These must go before the surface they belong to.
        if let Some(outside) = &self.outside {
            outside.viewport.destroy();
        }
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
        if let Some(fractional) = &self.fractional {
            fractional.destroy();
        }
    }
}

impl ShellState {
    pub fn new(
        conn: Connection,
        globals: &GlobalList,
        qh: QueueHandle<Self>,
        event_loop: LoopHandle<'static, Self>,
    ) -> Result<Self> {
        let shm = Shm::bind(globals, &qh).context("wl_shm is not available")?;
        let scaling = match (globals.bind(&qh, 1..=1, ()), globals.bind(&qh, 1..=1, ())) {
            (Ok(viewporter), Ok(manager)) => Some(Scaling {
                viewporter,
                manager,
            }),
            _ => None,
        };
        Ok(Self {
            registry: RegistryState::new(globals),
            compositor: CompositorState::bind(globals, &qh)
                .context("wl_compositor is not available")?,
            outputs: OutputState::new(globals, &qh),
            outputs_changed: false,
            seats: SeatState::new(globals, &qh),
            layer_shell: LayerShell::bind(globals, &qh)
                .context("zwlr_layer_shell_v1 is not available")?,
            session_lock: SessionLockState::new(globals, &qh),
            lock: Locking::default(),
            pool: SlotPool::new(1920 * 64 * 4, &shm).context("Failed to create a wl_shm pool")?,
            text_input: TextInput::bind(globals, &qh),
            shm,
            scaling,
            windows: Vec::new(),
            pointer: None,
            pointer_on: None,
            cursor: None,
            keyboard: None,
            keyboard_on: None,
            held: Vec::new(),
            conn,
            qh,
            event_loop,
        })
    }

    pub fn add_window(&mut self, window: Rc<ShellWindow>, surface: Surface) {
        self.windows.push(Managed {
            window,
            surface,
            live: None,
        });
    }

    /// The names of the outputs, if they changed since the last call.
    pub fn changed_outputs(&mut self) -> Option<Vec<String>> {
        std::mem::take(&mut self.outputs_changed).then(|| {
            self.outputs
                .outputs()
                .filter_map(|output| self.outputs.info(&output)?.name)
                .collect()
        })
    }

    /// The output called `name`.
    fn output(&self, name: &str) -> Option<WlOutput> {
        self.outputs.outputs().find(|output| {
            self.outputs
                .info(output)
                .is_some_and(|info| info.name.as_deref() == Some(name))
        })
    }

    /// The window shown on `surface`.
    pub fn window_on(&self, surface: &WlSurface) -> Option<Rc<ShellWindow>> {
        self.windows
            .iter()
            .find(|managed| {
                managed
                    .live
                    .as_ref()
                    .is_some_and(|live| live.on.wl_surface() == surface)
            })
            .map(|managed| Rc::clone(&managed.window))
    }

    fn live_mut(&mut self, surface: &WlSurface) -> Option<&mut Live> {
        self.windows
            .iter_mut()
            .filter_map(|managed| managed.live.as_mut())
            .find(|live| live.on.wl_surface() == surface)
    }

    /// Bring every surface in line with its window, and draw what changed.
    pub fn update_surfaces(&mut self) {
        // Only this state still knows a window whose component is gone.
        while let Some(index) = self
            .windows
            .iter()
            .position(|managed| Rc::strong_count(&managed.window) == 1)
        {
            self.close(index);
            self.windows.remove(index);
        }
        for index in 0..self.windows.len() {
            let managed = &self.windows[index];
            let shown = managed.surface.is_shown();
            let kind = managed.surface.0.kind.borrow().clone();

            let gone = managed
                .live
                .as_ref()
                .is_some_and(|live| !shown || live.closed || !self.fits(live, &kind));
            if gone {
                self.close(index);
            }
            if !shown {
                continue;
            }
            match kind {
                Kind::Layer(spec) => self.update_layer(index, spec),
                Kind::Lock(output) => self.update_lock(index, &output),
            }
            if let Err(error) = self.draw(index) {
                tracing::error!("Failed to draw a window: {error:#}");
            }
        }

        self.show_cursor();
        let field = self
            .text_input
            .surface()
            .cloned()
            .and_then(|surface| self.window_on(&surface))
            .and_then(|window| window.text_field());
        self.text_input.sync(field);
    }

    /// Whether what a window is on can become `kind` without being made anew.
    fn fits(&self, live: &Live, kind: &Kind) -> bool {
        match (&live.on, kind) {
            // These are fixed when it is made.
            (On::Layer(_, old), Kind::Layer(new)) => {
                old.closes_on_outside_press == new.closes_on_outside_press
                    && old.output == new.output
                    && old.takes_pointer == new.takes_pointer
            }
            (On::Lock(_, output), Kind::Lock(_)) => self.outputs.outputs().any(|o| o == *output),
            _ => false,
        }
    }

    fn update_layer(&mut self, index: usize, spec: SurfaceSpec) {
        let Some(live) = &mut self.windows[index].live else {
            let output = match &spec.output {
                Some(name) => match self.output(name) {
                    Some(output) => Some(output),
                    None => return,
                },
                // Without any output the compositor would close it at once.
                None if self.outputs.outputs().next().is_none() => return,
                None => None,
            };
            self.open_layer(index, spec, output.as_ref());
            return;
        };
        if let On::Layer(layer, old) = &mut live.on
            && *old != spec
        {
            describe(layer, &spec);
            layer.commit();
            *old = spec;
        }
    }

    fn update_lock(&mut self, index: usize, output: &str) {
        if self.windows[index].live.is_some() {
            return;
        }
        let Some((lock, output)) = self.lock.session().cloned().zip(self.output(output)) else {
            return;
        };
        let surface = self.compositor.create_surface(&self.qh);
        let (viewport, fractional) = self.scale(&surface);
        let surface = lock.create_lock_surface(surface, &output, &self.qh);
        self.show_on(index, On::Lock(surface, output), viewport, fractional);
    }

    /// What scales `surface`, if the compositor can by any factor.
    fn scale(&self, surface: &WlSurface) -> (Option<WpViewport>, Option<WpFractionalScaleV1>) {
        self.scaling
            .as_ref()
            .map(|scaling| {
                (
                    scaling.viewporter.get_viewport(surface, &self.qh, ()),
                    scaling
                        .manager
                        .get_fractional_scale(surface, &self.qh, surface.clone()),
                )
            })
            .unzip()
    }

    fn show_on(
        &mut self,
        index: usize,
        on: On,
        viewport: Option<WpViewport>,
        fractional: Option<WpFractionalScaleV1>,
    ) {
        let managed = &mut self.windows[index];
        managed.window.repaint_all();
        managed.live = Some(Live {
            outside: None,
            on,
            size: (0, 0),
            viewport,
            fractional,
            scale: 1.0,
            configured: false,
            frame_pending: false,
            closed: false,
        });
    }

    /// Ask the compositor to lock the session. Only windows made for that are
    /// visible from then on.
    pub fn lock_session(&mut self) -> Result<()> {
        let lock = self
            .session_lock
            .lock(&self.qh)
            .context("The compositor cannot lock the session")?;
        self.lock = Locking::Asked(lock);
        Ok(())
    }

    pub fn locking(&self) -> &Locking {
        &self.lock
    }

    /// Unlock the session, and see to it that the compositor knows. Whether
    /// it was locked: until it is, there is nothing to unlock.
    pub fn unlock_session(&mut self) -> Result<bool> {
        let Locking::Locked(lock) = &self.lock else {
            return Ok(false);
        };
        lock.unlock();
        // Without this the message could end with the process, and the
        // session would stay locked with nobody to unlock it.
        self.conn
            .roundtrip()
            .context("The compositor does not answer")?;
        Ok(true)
    }

    fn open_layer(&mut self, index: usize, spec: SurfaceSpec, output: Option<&WlOutput>) {
        let outside = self
            .scaling
            .as_ref()
            .filter(|_| spec.closes_on_outside_press)
            .map(|scaling| {
                let surface = self.compositor.create_surface(&self.qh);
                let viewport = scaling.viewporter.get_viewport(&surface, &self.qh, ());
                let layer = self.layer_shell.create_layer_surface(
                    &self.qh,
                    surface,
                    spec.layer,
                    Some(spec.namespace),
                    output,
                );
                layer.set_anchor(Anchor::all());
                // Below the bar too: a press on the bar is also outside.
                layer.set_exclusive_zone(-1);
                layer.commit();
                Outside { layer, viewport }
            });

        let surface = self.compositor.create_surface(&self.qh);
        let (viewport, fractional) = self.scale(&surface);
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            surface,
            spec.layer,
            Some(spec.namespace),
            output,
        );
        describe(&layer, &spec);
        if !spec.takes_pointer {
            match Region::new(&self.compositor) {
                Ok(nothing) => layer.set_input_region(Some(nothing.wl_region())),
                Err(error) => tracing::error!("The pointer does not go through: {error}"),
            }
        }
        layer.commit();

        self.show_on(index, On::Layer(layer, spec), viewport, fractional);
        if let Some(live) = &mut self.windows[index].live {
            live.outside = outside;
        }
    }

    fn close(&mut self, index: usize) {
        let Some(live) = self.windows[index].live.take() else {
            return;
        };
        let surface = live.on.wl_surface();
        let window = Rc::clone(&self.windows[index].window);
        if self.pointer_on.as_ref() == Some(surface) {
            self.pointer_on = None;
            window.dispatch(WindowEvent::PointerExited);
        }
        if self.keyboard_on.as_ref() == Some(surface) {
            self.keyboard_on = None;
            self.release_keys(&window);
            window.dispatch(WindowEvent::WindowActiveChanged(false));
        }
    }

    fn draw(&mut self, index: usize) -> Result<()> {
        let Managed { window, live, .. } = &mut self.windows[index];
        let Some(live) = live.as_mut().filter(|live| live.configured) else {
            return Ok(());
        };
        let (width, height) = live.size;
        if width == 0 || height == 0 {
            return Ok(());
        }
        window.resize(width, height, live.scale);
        if live.frame_pending || !window.needs_redraw() {
            return Ok(());
        }

        let surface = live.on.wl_surface();
        let mut result = Ok(());
        window.paint(|size, pixels, changed| {
            let (buffer, canvas) = match self.pool.create_buffer(
                size.width as i32,
                size.height as i32,
                size.width as i32 * 4,
                wl_shm::Format::Argb8888,
            ) {
                Ok(created) => created,
                Err(error) => {
                    result = Err(error).context("no wl_shm buffer");
                    return;
                }
            };
            copy_pixels(pixels, canvas);
            if let Err(error) = buffer.attach_to(surface) {
                result = Err(error).context("the wl_shm buffer is in use");
                return;
            }
            for (origin, size) in changed.iter() {
                surface.damage_buffer(origin.x, origin.y, size.width as i32, size.height as i32);
            }
        });
        result?;

        match &live.viewport {
            Some(viewport) => viewport.set_destination(width as i32, height as i32),
            None => surface.set_buffer_scale(live.scale as i32),
        }
        surface.frame(&self.qh, surface.clone());
        live.frame_pending = true;
        surface.commit();
        Ok(())
    }

    fn show_cursor(&mut self) {
        let Some(icon) = self
            .pointer_on
            .as_ref()
            .and_then(|surface| self.window_on(surface))
            .map(|window| window.cursor())
        else {
            return;
        };
        if self.cursor != Some(icon)
            && let Some(pointer) = &self.pointer
        {
            if let Err(error) = pointer.set_cursor(&self.conn, icon) {
                tracing::debug!("Failed to set the cursor: {error}");
            }
            self.cursor = Some(icon);
        }
    }

    fn release_keys(&mut self, window: &ShellWindow) {
        for text in self.held.drain(..) {
            window.dispatch(WindowEvent::KeyReleased { text });
        }
    }

    fn focus_keyboard(&mut self, surface: WlSurface) {
        self.keyboard_on = Some(surface);
        if let Some(window) = self.focused_window() {
            window.dispatch(WindowEvent::WindowActiveChanged(true));
        }
    }

    /// The surface that has the keyboard when nothing told so: keys come only
    /// while one has it, but the toolkit does not pass on that a surface got
    /// it before the first keymap came. A lock screen must not miss keys.
    fn expects_keys(&self) -> Option<WlSurface> {
        self.windows
            .iter()
            .filter_map(|managed| managed.live.as_ref())
            .find(|live| match &live.on {
                On::Layer(_, spec) => spec.keyboard != KeyboardInteractivity::None,
                On::Lock(..) => true,
            })
            .map(|live| live.on.wl_surface().clone())
    }

    fn focused_window(&self) -> Option<Rc<ShellWindow>> {
        self.keyboard_on
            .as_ref()
            .and_then(|surface| self.window_on(surface))
    }

    fn repeat_key(&mut self, event: &KeyEvent) {
        if let (Some(window), Some(text)) = (self.focused_window(), key_text(event)) {
            window.dispatch(WindowEvent::KeyPressRepeated { text });
        }
    }
}

fn describe(layer: &LayerSurface, spec: &SurfaceSpec) {
    layer.set_layer(spec.layer);
    layer.set_anchor(spec.anchor);
    layer.set_size(spec.size.0, spec.size.1);
    layer.set_margin(
        spec.margin.top,
        spec.margin.right,
        spec.margin.bottom,
        spec.margin.left,
    );
    layer.set_exclusive_zone(spec.exclusive_zone);
    layer.set_keyboard_interactivity(spec.keyboard);
}

/// Slint's premultiplied RGBA as `wl_shm`'s native-endian ARGB words.
fn copy_pixels(pixels: &[PremultipliedRgbaColor], canvas: &mut [u8]) {
    let (words, _) = canvas.as_chunks_mut::<4>();
    for (pixel, word) in pixels.iter().zip(words) {
        *word = u32::from_be_bytes([pixel.alpha, pixel.red, pixel.green, pixel.blue]).to_ne_bytes();
    }
}

/// Logical pixels to scroll: whole notches of a wheel, else what a touchpad measured.
fn scrolled(axis: AxisScroll) -> f32 {
    let distance = if axis.discrete != 0 {
        f64::from(axis.discrete) * WHEEL_STEP
    } else {
        axis.absolute
    };
    -distance as f32
}

impl CompositorHandler for ShellState {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        scale: i32,
    ) {
        if let Some(live) = self.live_mut(surface)
            && live.fractional.is_none()
        {
            live.scale = scale.max(1) as f32;
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        if let Some(live) = self.live_mut(surface) {
            live.frame_pending = false;
        }
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }
}

impl LayerShellHandler for ShellState {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        for managed in &mut self.windows {
            if let Some(live) = &mut managed.live
                && (matches!(&live.on, On::Layer(own, _) if own == layer)
                    || live.outside.as_ref().is_some_and(|o| o.layer == *layer))
            {
                live.closed = true;
            }
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let (width, height) = configure.new_size;
        if let Some(live) = self.live_mut(layer.wl_surface()) {
            let or_asked = |given, asked| if given == 0 { asked } else { given };
            let On::Layer(_, spec) = &live.on else {
                return;
            };
            live.size = (or_asked(width, spec.size.0), or_asked(height, spec.size.1));
            live.configured = true;
            return;
        }

        let outside = self.windows.iter().find_map(|managed| {
            managed
                .live
                .as_ref()
                .and_then(|live| live.outside.as_ref())
                .filter(|outside| outside.layer == *layer)
        });
        if let Some(outside) = outside {
            // One clear pixel, stretched over the output.
            match self.pool.create_buffer(1, 1, 4, wl_shm::Format::Argb8888) {
                Ok((buffer, canvas)) => {
                    canvas.fill(0);
                    outside
                        .viewport
                        .set_destination(width.max(1) as i32, height.max(1) as i32);
                    if buffer.attach_to(layer.wl_surface()).is_ok() {
                        layer.wl_surface().damage_buffer(0, 0, 1, 1);
                        layer.commit();
                    }
                }
                Err(error) => tracing::error!("Failed to cover the output: {error}"),
            }
        }
    }
}

impl SessionLockHandler for ShellState {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, lock: SessionLock) {
        self.lock = Locking::Locked(lock);
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.lock = Locking::Refused;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        if let Some(live) = self.live_mut(surface.wl_surface()) {
            live.size = configure.new_size;
            live.configured = true;
        }
    }
}

impl SeatHandler for ShellState {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            let cursor_surface = self.compositor.create_surface(qh);
            match self.seats.get_pointer_with_theme(
                qh,
                &seat,
                self.shm.wl_shm(),
                cursor_surface,
                ThemeSpec::System,
            ) {
                Ok(pointer) => self.pointer = Some(pointer),
                Err(error) => tracing::error!("Failed to use the pointer: {error}"),
            }
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            match self.seats.get_keyboard_with_repeat(
                qh,
                &seat,
                None,
                self.event_loop.clone(),
                Box::new(|state, _, event| state.repeat_key(&event)),
            ) {
                Ok(keyboard) => self.keyboard = Some(keyboard),
                Err(error) => tracing::error!("Failed to use the keyboard: {error}"),
            }
            self.text_input.attach(&seat, qh);
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer
            && let Some(pointer) = self.pointer.take()
        {
            pointer.pointer().release();
            self.pointer_on = None;
        }
        if capability == Capability::Keyboard
            && let Some(keyboard) = self.keyboard.take()
        {
            keyboard.release();
            self.keyboard_on = None;
            self.held.clear();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl PointerHandler for ShellState {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            let Some(window) = self.window_on(&event.surface) else {
                if matches!(event.kind, PointerEventKind::Press { .. }) {
                    self.pressed_outside(&event.surface);
                }
                continue;
            };
            let position = LogicalPosition::new(event.position.0 as f32, event.position.1 as f32);
            match event.kind {
                PointerEventKind::Enter { .. } => {
                    self.pointer_on = Some(event.surface.clone());
                    // The compositor asks for the cursor anew on every enter.
                    self.cursor = None;
                    window.dispatch(WindowEvent::PointerMoved { position });
                }
                PointerEventKind::Leave { .. } => {
                    self.pointer_on = None;
                    window.dispatch(WindowEvent::PointerExited);
                }
                PointerEventKind::Motion { .. } => {
                    window.dispatch(WindowEvent::PointerMoved { position });
                }
                PointerEventKind::Press { button, .. } => {
                    window.dispatch(WindowEvent::PointerPressed {
                        position,
                        button: pointer_button(button),
                    });
                }
                PointerEventKind::Release { button, .. } => {
                    window.dispatch(WindowEvent::PointerReleased {
                        position,
                        button: pointer_button(button),
                    });
                }
                PointerEventKind::Axis {
                    horizontal,
                    vertical,
                    ..
                } => {
                    window.dispatch(WindowEvent::PointerScrolled {
                        position,
                        delta_x: scrolled(horizontal),
                        delta_y: scrolled(vertical),
                    });
                }
            }
        }
    }
}

impl ShellState {
    fn pressed_outside(&self, surface: &WlSurface) {
        let window = self.windows.iter().find_map(|managed| {
            let outside = managed.live.as_ref()?.outside.as_ref()?;
            (outside.layer.wl_surface() == surface).then(|| Rc::clone(&managed.window))
        });
        if let Some(window) = window {
            window.dispatch(WindowEvent::CloseRequested);
        }
    }
}

impl KeyboardHandler for ShellState {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        surface: &WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        self.focus_keyboard(surface.clone());
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        surface: &WlSurface,
        _: u32,
    ) {
        if self.keyboard_on.as_ref() != Some(surface) {
            return;
        }
        if let Some(window) = self.focused_window() {
            self.release_keys(&window);
            window.dispatch(WindowEvent::WindowActiveChanged(false));
        }
        self.keyboard_on = None;
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        if self.keyboard_on.is_none()
            && let Some(surface) = self.expects_keys()
        {
            self.focus_keyboard(surface);
        }
        if let (Some(window), Some(text)) = (self.focused_window(), key_text(&event)) {
            self.held.push(text.clone());
            window.dispatch(WindowEvent::KeyPressed { text });
        }
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        if let (Some(window), Some(text)) = (self.focused_window(), key_text(&event)) {
            self.held.retain(|held| *held != text);
            window.dispatch(WindowEvent::KeyReleased { text });
        }
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        _: Modifiers,
        _: u32,
    ) {
    }
}

impl OutputHandler for ShellState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.outputs_changed = true;
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.outputs_changed = true;
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.outputs_changed = true;
    }
}

impl ShmHandler for ShellState {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for ShellState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

impl Dispatch<WpFractionalScaleV1, WlSurface> for ShellState {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface: &WlSurface,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event
            && let Some(live) = state.live_mut(surface)
        {
            live.scale = scale as f32 / 120.0;
        }
    }
}

/// Protocol objects that send nothing.
macro_rules! silent {
    ($($object:ty => $event:ty),* $(,)?) => {
        $(impl Dispatch<$object, ()> for ShellState {
            fn event(
                _: &mut Self,
                _: &$object,
                _: $event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        })*
    };
}
silent! {
    WpFractionalScaleManagerV1 => wp_fractional_scale_manager_v1::Event,
    WpViewporter => wp_viewporter::Event,
    WpViewport => wp_viewport::Event,
}

smithay_client_toolkit::delegate_compositor!(ShellState);
smithay_client_toolkit::delegate_output!(ShellState);
smithay_client_toolkit::delegate_seat!(ShellState);
smithay_client_toolkit::delegate_pointer!(ShellState);
smithay_client_toolkit::delegate_keyboard!(ShellState);
smithay_client_toolkit::delegate_layer!(ShellState);
smithay_client_toolkit::delegate_session_lock!(ShellState);
smithay_client_toolkit::delegate_shm!(ShellState);
smithay_client_toolkit::delegate_registry!(ShellState);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_become_native_endian_argb() {
        let pixel = PremultipliedRgbaColor {
            red: 0x11,
            green: 0x22,
            blue: 0x33,
            alpha: 0x44,
        };
        let mut canvas = [0; 4];
        copy_pixels(&[pixel], &mut canvas);
        assert_eq!(canvas, 0x4411_2233u32.to_ne_bytes());
    }

    #[test]
    fn a_wheel_scrolls_by_notches_and_a_touchpad_by_distance() {
        let wheel = AxisScroll {
            absolute: 15.0,
            discrete: 1,
            stop: false,
        };
        let touchpad = AxisScroll {
            absolute: 7.5,
            discrete: 0,
            stop: false,
        };
        assert_eq!(scrolled(wheel), -48.0);
        assert_eq!(scrolled(touchpad), -7.5);
    }
}
