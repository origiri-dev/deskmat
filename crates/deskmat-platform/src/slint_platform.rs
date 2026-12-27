//! The Slint platform: hands out prepared windows and wakes the event loop.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use calloop::ping::Ping;
use slint::EventLoopError;
use slint::platform::{EventLoopProxy, Platform, PlatformError, WindowAdapter};

use crate::window::ShellWindow;

pub(crate) type Task = Box<dyn FnOnce() + Send>;

/// The window the next Slint component is created in.
pub(crate) type NextWindow = Rc<RefCell<Option<Rc<ShellWindow>>>>;

pub(crate) struct ShellPlatform {
    pub next_window: NextWindow,
    pub proxy: Proxy,
    pub start: Instant,
}

impl Platform for ShellPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        match self.next_window.borrow_mut().take() {
            Some(window) => Ok(window),
            None => Err("create shell windows with ShellRuntime::window".into()),
        }
    }

    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(self.proxy.clone()))
    }
}

/// Runs closures from other threads on the UI thread.
#[derive(Clone)]
pub(crate) struct Proxy {
    pub tasks: mpsc::Sender<Task>,
    pub waker: Ping,
}

impl EventLoopProxy for Proxy {
    fn invoke_from_event_loop(&self, task: Task) -> Result<(), EventLoopError> {
        self.tasks
            .send(task)
            .map_err(|_| EventLoopError::EventLoopTerminated)?;
        self.waker.ping();
        Ok(())
    }

    /// The shell runs until its process ends, whichever windows are shown.
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        Ok(())
    }
}
