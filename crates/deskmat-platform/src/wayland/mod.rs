//! Wayland protocols and SCTK integration for `deskmat`.

pub mod layer_surface;
pub mod state;

pub use layer_surface::{create_bar_layer_surface, create_overlay_layer_surface};
pub use state::{map_pointer_button, DeskmatWaylandState, SurfaceConfigureState};
