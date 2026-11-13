//! Slint custom platform and software renderer integration.

pub mod software_window;

pub use software_window::{premultiplied_rgba_to_argb8888, LayerShellSoftwareWindow};

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use slint::platform::{EventLoopProxy, Platform, PlatformError, WindowAdapter};
use slint::EventLoopError;

type PendingTask = Box<dyn FnOnce() + Send + 'static>;

/// Proxy allowing background threads (e.g. `tokio`) to wake the `calloop`
/// event loop and run closures on the Slint UI thread.
pub struct DeskmatEventLoopProxy {
    tx: mpsc::Sender<PendingTask>,
    waker: calloop::ping::Ping,
}

impl EventLoopProxy for DeskmatEventLoopProxy {
    fn invoke_from_event_loop(&self, event: PendingTask) -> Result<(), EventLoopError> {
        self.tx
            .send(event)
            .map_err(|_| EventLoopError::EventLoopTerminated)?;
        self.waker.ping();
        Ok(())
    }

    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        Ok(())
    }
}

/// Slint [`Platform`] implementation supporting multiple pre-seeded window adapters
/// in FIFO creation order.
pub struct DeskmatPlatform {
    adapters: Rc<RefCell<VecDeque<Rc<dyn WindowAdapter>>>>,
    proxy: Option<Arc<DeskmatEventLoopProxy>>,
    start: Instant,
}

impl DeskmatPlatform {
    pub fn new(adapters: Rc<RefCell<VecDeque<Rc<dyn WindowAdapter>>>>) -> Self {
        Self {
            adapters,
            proxy: None,
            start: Instant::now(),
        }
    }

    pub fn with_proxy(
        adapters: Rc<RefCell<VecDeque<Rc<dyn WindowAdapter>>>>,
        tx: mpsc::Sender<PendingTask>,
        waker: calloop::ping::Ping,
    ) -> Self {
        Self {
            adapters,
            proxy: Some(Arc::new(DeskmatEventLoopProxy { tx, waker })),
            start: Instant::now(),
        }
    }
}

impl Platform for DeskmatPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        self.adapters.borrow_mut().pop_front().ok_or_else(|| {
            PlatformError::Other("No WindowAdapter queued in DeskmatPlatform".into())
        })
    }

    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        self.proxy
            .as_ref()
            .map(|p| Box::new(SharedProxy(Arc::clone(p))) as Box<dyn EventLoopProxy>)
    }
}

struct SharedProxy(Arc<DeskmatEventLoopProxy>);

impl EventLoopProxy for SharedProxy {
    fn invoke_from_event_loop(&self, event: PendingTask) -> Result<(), EventLoopError> {
        self.0.invoke_from_event_loop(event)
    }

    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        self.0.quit_event_loop()
    }
}
