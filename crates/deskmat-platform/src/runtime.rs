//! Main Wayland Layer Shell + Slint software renderer runtime and event loop.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use calloop::{ping, EventLoop};
use calloop_wayland_source::WaylandSource;
use slint::platform::WindowAdapter;
use smithay_client_toolkit::{
    compositor::CompositorState,
    output::OutputState,
    registry::RegistryState,
    seat::SeatState,
    shell::wlr_layer::{LayerShell, LayerSurface},
    shell::WaylandSurface,
    shm::Shm,
};
use tracing::{debug, info};
use wayland_client::globals::registry_queue_init;
use wayland_client::{Connection, Proxy, QueueHandle};

use deskmat_core::config::BarConfig;

use crate::renderer::{DeskmatPlatform, LayerShellSoftwareWindow};
use crate::wayland::{
    create_bar_layer_surface, create_overlay_layer_surface, DeskmatWaylandState,
};

type PendingTask = Box<dyn FnOnce() + Send + 'static>;

/// Choose how long `calloop::EventLoop::dispatch` may sleep when idle.
///
/// Honors Slint's next animation/timer deadline when present, capped at `max_idle`
/// so compositor events and shutdown checks stay responsive.
pub fn next_dispatch_timeout(
    next_slint_timer: Option<Duration>,
    max_idle: Duration,
) -> Option<Duration> {
    match next_slint_timer {
        Some(d) => Some(d.min(max_idle)),
        None => Some(max_idle),
    }
}

/// Configuration for a secondary overlay surface (such as the app launcher).
#[derive(Debug, Clone)]
pub struct OverlaySurfaceConfig {
    pub namespace: String,
    pub width: u32,
    pub height: u32,
    pub margin_top: i32,
    pub margin_left: i32,
}

struct ManagedSurface {
    layer_surface: LayerSurface,
    window: LayerShellSoftwareWindow,
    visible: Arc<AtomicBool>,
    was_visible: bool,
    primary: bool,
}

/// Wayland Layer Shell display runtime hosting one or more Slint software-rendered surfaces.
pub struct LayerShellRuntime {
    pub conn: Connection,
    pub event_loop: EventLoop<'static, DeskmatWaylandState>,
    pub state: DeskmatWaylandState,
    qh: QueueHandle<DeskmatWaylandState>,
    surfaces: Vec<ManagedSurface>,
    queued_adapters: Rc<RefCell<VecDeque<Rc<dyn WindowAdapter>>>>,
    pending_rx: mpsc::Receiver<PendingTask>,
}

impl LayerShellRuntime {
    /// Initialize the runtime with the primary bar surface and register `DeskmatPlatform`.
    pub fn new(bar_config: &BarConfig) -> Result<Self> {
        let conn = Connection::connect_to_env()
            .context("Failed to connect to Wayland display server")?;

        let (globals, event_queue) = registry_queue_init::<DeskmatWaylandState>(&conn)
            .context("Failed to initialize Wayland registry queue")?;
        let qh = event_queue.handle();

        let mut event_loop = EventLoop::<DeskmatWaylandState>::try_new()
            .context("Failed to initialize calloop event loop")?;

        WaylandSource::new(conn.clone(), event_queue)
            .insert(event_loop.handle())
            .map_err(|e| anyhow!("Failed to insert WaylandSource into calloop: {e}"))?;

        let (waker, ping_source) = ping::make_ping()
            .context("Failed to create calloop ping source for Slint event loop proxy")?;
        event_loop
            .handle()
            .insert_source(ping_source, |_, _, _| {
                // Wake-up only; pending closures are drained after dispatch.
            })
            .map_err(|e| anyhow!("Failed to insert ping source into calloop: {e}"))?;

        let (pending_tx, pending_rx) = mpsc::channel::<PendingTask>();

        let compositor_state =
            CompositorState::bind(&globals, &qh).context("wl_compositor is not available")?;
        let layer_shell =
            LayerShell::bind(&globals, &qh).context("zwlr_layer_shell_v1 is not available")?;
        let shm = Shm::bind(&globals, &qh).context("wl_shm is not available")?;
        let output_state = OutputState::new(&globals, &qh);
        let seat_state = SeatState::new(&globals, &qh);

        let bar_surface =
            create_bar_layer_surface(&compositor_state, &layer_shell, None, bar_config, &qh);
        let bar_id = bar_surface.wl_surface().id();

        let mut state = DeskmatWaylandState::new(
            RegistryState::new(&globals),
            compositor_state,
            output_state,
            seat_state,
            layer_shell,
            shm,
        );

        // Initial handshake with compositor to receive configured dimensions for the bar.
        for _ in 0..20 {
            let _ = conn.flush();
            event_loop.dispatch(Some(Duration::from_millis(10)), &mut state)?;
            if state
                .configure_state(&bar_id)
                .is_some_and(|st| st.configured)
            {
                break;
            }
        }

        let cfg = state.configure_state(&bar_id).unwrap_or_default();
        let surface_width = if cfg.width > 0 { cfg.width } else { 1920 };
        let surface_height = if cfg.height > 0 {
            cfg.height
        } else {
            bar_config.height
        };
        debug!(
            "Wayland compositor delivered bar dimensions: {}x{}",
            surface_width, surface_height
        );

        let bar_window = LayerShellSoftwareWindow::new(&state.shm, surface_width, surface_height)
            .context("Failed to create LayerShellSoftwareWindow for bar")?;
        let bar_adapter: Rc<dyn WindowAdapter> = bar_window.adapter();
        state.register_window(bar_id, Rc::clone(&bar_adapter));

        let queued_adapters = Rc::new(RefCell::new(VecDeque::from([bar_adapter])));

        let platform = Box::new(DeskmatPlatform::with_proxy(
            Rc::clone(&queued_adapters),
            pending_tx,
            waker,
        ));
        slint::platform::set_platform(platform)
            .map_err(|e| anyhow!("Failed to register Slint platform: {e}"))?;

        info!(
            "deskmat-platform: Slint software renderer Wayland Layer Shell initialized ({}x{})",
            surface_width, surface_height
        );

        Ok(Self {
            conn,
            event_loop,
            state,
            qh,
            surfaces: vec![ManagedSurface {
                layer_surface: bar_surface,
                window: bar_window,
                visible: Arc::new(AtomicBool::new(true)),
                was_visible: true,
                primary: true,
            }],
            queued_adapters,
            pending_rx,
        })
    }

    /// Add a secondary overlay layer surface and queue its Slint [`WindowAdapter`]
    /// so the next `SlintWindow::new()` call binds to it.
    ///
    /// Returns a visibility toggle handle; start it `false` to keep the overlay unmapped
    /// until opened.
    pub fn add_overlay_surface(
        &mut self,
        config: &OverlaySurfaceConfig,
        initially_visible: bool,
    ) -> Result<Arc<AtomicBool>> {
        let layer_surface = create_overlay_layer_surface(
            &self.state.compositor_state,
            &self.state.layer_shell,
            None,
            &config.namespace,
            config.width,
            config.height,
            config.margin_top,
            config.margin_left,
            &self.qh,
        );
        let id = layer_surface.wl_surface().id();

        let window = LayerShellSoftwareWindow::new(&self.state.shm, config.width, config.height)
            .with_context(|| format!("Failed to create overlay window '{}'", config.namespace))?;
        let adapter: Rc<dyn WindowAdapter> = window.adapter();
        self.state.register_window(id, Rc::clone(&adapter));
        self.queued_adapters.borrow_mut().push_back(adapter);

        let visible = Arc::new(AtomicBool::new(initially_visible));
        if !initially_visible {
            window.unmap(layer_surface.wl_surface());
        }

        self.surfaces.push(ManagedSurface {
            layer_surface,
            window,
            visible: Arc::clone(&visible),
            was_visible: initially_visible,
            primary: false,
        });

        Ok(visible)
    }

    fn drain_pending_tasks(&self) {
        while let Ok(task) = self.pending_rx.try_recv() {
            task();
        }
    }

    /// Step the Wayland event loop, draining Slint proxy tasks and rendering all visible surfaces.
    pub fn step_with_timeout(&mut self, timeout: Option<Duration>) -> Result<bool> {
        let _ = self.conn.flush();
        self.event_loop.dispatch(timeout, &mut self.state)?;

        self.drain_pending_tasks();
        slint::platform::update_timers_and_animations();

        for surface in &mut self.surfaces {
            let id = surface.layer_surface.wl_surface().id();
            if let Some(cfg) = self.state.configure_state(&id) {
                if cfg.closed && surface.primary {
                    self.state.running = false;
                    return Ok(false);
                }
                if cfg.configured && cfg.width > 0 && cfg.height > 0
                    && (cfg.width != surface.window.width()
                        || cfg.height != surface.window.height())
                {
                    surface.window.resize(cfg.width, cfg.height);
                }
            }

            let is_visible = surface.visible.load(Ordering::Relaxed);
            if !is_visible {
                if surface.was_visible {
                    surface.window.unmap(surface.layer_surface.wl_surface());
                    surface.was_visible = false;
                }
                continue;
            }

            if !surface.was_visible {
                surface.window.request_redraw();
                surface.was_visible = true;
            }

            if let Err(e) = surface
                .window
                .render_if_needed(surface.layer_surface.wl_surface())
            {
                debug!("Render error on surface {id:?}: {e}");
            }
        }

        Ok(self.state.running)
    }

    /// Run the main event loop blocking until terminated, sleeping until the next
    /// Wayland event, `invoke_from_event_loop` wake-up, or Slint timer deadline.
    pub fn run(&mut self) -> Result<()> {
        const MAX_IDLE: Duration = Duration::from_secs(5);
        loop {
            let timeout =
                next_dispatch_timeout(slint::platform::duration_until_next_timer_update(), MAX_IDLE);
            if !self.step_with_timeout(timeout)? {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_dispatch_timeout_caps_at_max_idle() {
        let max_idle = Duration::from_secs(5);
        assert_eq!(next_dispatch_timeout(None, max_idle), Some(max_idle));
        assert_eq!(
            next_dispatch_timeout(Some(Duration::from_millis(16)), max_idle),
            Some(Duration::from_millis(16))
        );
        assert_eq!(
            next_dispatch_timeout(Some(Duration::from_secs(30)), max_idle),
            Some(max_idle)
        );
    }
}
