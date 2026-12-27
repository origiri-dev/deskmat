//! `deskmat-platform`: Slint windows on Wayland layer-shell surfaces.
//!
//! [`Windows::create`] makes a Slint window whose surface is described by
//! a [`SurfaceSpec`]. Showing the window creates the surface, hiding it
//! destroys the surface, and [`Surface::update`] changes the description at
//! any time. The runtime carries each change to the compositor.

mod keys;
mod runtime;
mod slint_platform;
mod state;
mod surface;
mod text_input;
mod window;

pub use runtime::{Lock, ShellRuntime, Windows};
pub use surface::{Margin, Surface, SurfaceSpec};

pub use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
