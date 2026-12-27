//! What a window's layer surface looks like, and the handle that changes it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};

/// Distance from the edges the surface is anchored to, in logical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Margin {
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub left: i32,
}

/// Describes a layer surface.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceSpec {
    /// The layer-shell namespace, which compositor rules match on.
    pub namespace: &'static str,
    pub layer: Layer,
    /// The name of the output it is on, or `None` for the one the compositor
    /// chooses, which is the one in use. While there is no output of that
    /// name, there is no surface.
    pub output: Option<String>,
    /// The edges it sticks to. With none, it is centered on the output.
    pub anchor: Anchor,
    /// Logical size. Zero takes what the output offers between two anchored edges.
    pub size: (u32, u32),
    pub margin: Margin,
    /// Space other windows leave free for it, without the margin on its own edge.
    pub exclusive_zone: i32,
    pub keyboard: KeyboardInteractivity,
    /// Pressing anywhere else asks the window to close.
    pub closes_on_outside_press: bool,
}

#[derive(Debug)]
pub(crate) struct Shared {
    pub spec: RefCell<SurfaceSpec>,
    pub shown: Cell<bool>,
}

/// Handle to a window's surface. Lives on the UI thread; clones refer to the same surface.
#[derive(Debug, Clone)]
pub struct Surface(pub(crate) Rc<Shared>);

impl Surface {
    pub(crate) fn new(spec: SurfaceSpec) -> Self {
        Self(Rc::new(Shared {
            spec: RefCell::new(spec),
            shown: Cell::new(false),
        }))
    }

    /// Change the surface's description. A shown surface follows on the next
    /// turn of the event loop.
    pub fn update(&self, change: impl FnOnce(&mut SurfaceSpec)) {
        change(&mut self.0.spec.borrow_mut());
    }

    /// The output its description names.
    pub fn output(&self) -> Option<String> {
        self.0.spec.borrow().output.clone()
    }

    /// Whether the window is shown.
    pub fn is_shown(&self) -> bool {
        self.0.shown.get()
    }
}
