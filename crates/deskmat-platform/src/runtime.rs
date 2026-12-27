//! The event loop: Wayland, Slint's timers, and work from other threads.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Instant;

use anyhow::{Context, Result, anyhow};
use calloop::{EventLoop, ping};
use calloop_wayland_source::WaylandSource;
use slint::PlatformError;
use smithay_client_toolkit::reexports::client::Connection;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;

use crate::slint_platform::{NextWindow, Proxy, ShellPlatform, Task};
use crate::state::ShellState;
use crate::surface::{Surface, SurfaceSpec};
use crate::window::ShellWindow;

/// Gets the names of the outputs.
type OutputsChanged = Box<dyn FnMut(&[String])>;
type Created = (Rc<ShellWindow>, Surface);

/// Owns the Wayland connection and runs the shell's windows.
pub struct ShellRuntime {
    event_loop: EventLoop<'static, ShellState>,
    state: ShellState,
    tasks: mpsc::Receiver<Task>,
    windows: Windows,
    outputs_changed: Option<OutputsChanged>,
}

/// Creates the shell's windows. Lives on the UI thread.
#[derive(Clone)]
pub struct Windows {
    next: NextWindow,
    /// Those the event loop has not taken over yet.
    created: Rc<RefCell<Vec<Created>>>,
}

impl Windows {
    /// Create the Slint component `new` makes in a window of its own on a
    /// surface described by `spec`. The surface exists while the window is
    /// shown, the window as long as the component.
    pub fn create<C>(
        &self,
        spec: SurfaceSpec,
        new: impl FnOnce() -> Result<C, PlatformError>,
    ) -> Result<(C, Surface)> {
        let surface = Surface::new(spec);
        let window = ShellWindow::new(surface.clone());
        *self.next.borrow_mut() = Some(Rc::clone(&window));
        let component = new()?;
        self.created.borrow_mut().push((window, surface.clone()));
        Ok((component, surface))
    }
}

impl ShellRuntime {
    /// Connect to the compositor and become Slint's platform.
    pub fn new() -> Result<Self> {
        let conn = Connection::connect_to_env()
            .context("Failed to connect to the Wayland display server")?;
        let (globals, queue) = registry_queue_init::<ShellState>(&conn)
            .context("Failed to read the Wayland registry")?;
        let qh = queue.handle();
        let event_loop = EventLoop::try_new().context("Failed to create the event loop")?;
        let handle = event_loop.handle();

        WaylandSource::new(conn.clone(), queue)
            .insert(handle.clone())
            .map_err(|e| anyhow!("Failed to listen to the compositor: {e}"))?;
        let (waker, wakes) = ping::make_ping().context("Failed to create the event loop waker")?;
        handle
            // Waking up is all it does; `turn` runs the tasks.
            .insert_source(wakes, |_, _, _| {})
            .map_err(|e| anyhow!("Failed to listen to other threads: {e}"))?;

        let state = ShellState::new(conn, &globals, qh, handle)?;
        let (sender, tasks) = mpsc::channel();
        let next_window = Rc::new(RefCell::new(None));
        slint::platform::set_platform(Box::new(ShellPlatform {
            next_window: Rc::clone(&next_window),
            proxy: Proxy {
                tasks: sender,
                waker,
            },
            start: Instant::now(),
        }))
        .map_err(|e| anyhow!("Failed to register the Slint platform: {e}"))?;

        Ok(Self {
            event_loop,
            state,
            tasks,
            windows: Windows {
                next: next_window,
                created: Rc::default(),
            },
            outputs_changed: None,
        })
    }

    /// Creates windows, now and while the event loop runs.
    pub fn windows(&self) -> Windows {
        self.windows.clone()
    }

    /// Call `changed` with the names of the outputs, once they are known and
    /// whenever they change.
    pub fn on_outputs_changed(&mut self, changed: impl FnMut(&[String]) + 'static) {
        self.outputs_changed = Some(Box::new(changed));
    }

    /// Run until the connection to the compositor ends.
    pub fn run(mut self) -> Result<()> {
        loop {
            self.turn();
            self.event_loop
                .dispatch(
                    slint::platform::duration_until_next_timer_update(),
                    &mut self.state,
                )
                .context("The connection to the compositor ended")?;
        }
    }

    fn turn(&mut self) {
        while let Ok(task) = self.tasks.try_recv() {
            task();
        }
        if let Some(outputs) = self.state.changed_outputs()
            && let Some(changed) = &mut self.outputs_changed
        {
            changed(&outputs);
        }
        // Twice: a new surface size makes bindings change, and what they
        // change belongs in the same frame.
        for _ in 0..2 {
            slint::platform::update_timers_and_animations();
            for (window, surface) in self.windows.created.borrow_mut().drain(..) {
                self.state.add_window(window, surface);
            }
            self.state.update_surfaces();
        }
    }
}
