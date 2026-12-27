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
    /// Without it, presses go to what is below.
    pub takes_pointer: bool,
    /// Pressing anywhere else asks the window to close.
    pub closes_on_outside_press: bool,
}

/// What a window is shown on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Kind {
    Layer(SurfaceSpec),
    /// All of the output called so, while the session is locked.
    Lock(String),
}

#[derive(Debug)]
pub(crate) struct Shared {
    pub kind: RefCell<Kind>,
    pub shown: Cell<bool>,
}

/// Handle to a window's layer surface. Lives on the UI thread; clones refer to the same surface.
#[derive(Debug, Clone)]
pub struct Surface(pub(crate) Rc<Shared>);

impl Surface {
    pub(crate) fn new(kind: Kind) -> Self {
        Self(Rc::new(Shared {
            kind: RefCell::new(kind),
            shown: Cell::new(false),
        }))
    }

    /// Change the surface's description. A shown surface follows on the next
    /// turn of the event loop.
    pub fn update(&self, change: impl FnOnce(&mut SurfaceSpec)) {
        if let Kind::Layer(spec) = &mut *self.0.kind.borrow_mut() {
            change(spec);
        }
    }

    /// The output its description names.
    pub fn output(&self) -> Option<String> {
        match &*self.0.kind.borrow() {
            Kind::Layer(spec) => spec.output.clone(),
            Kind::Lock(output) => Some(output.clone()),
        }
    }

    /// Whether the window is shown.
    pub fn is_shown(&self) -> bool {
        self.0.shown.get()
    }
}
