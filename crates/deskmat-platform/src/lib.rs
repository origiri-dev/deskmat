//! `deskmat-platform`: Wayland layer-shell runtime, input handling, and Slint custom platform for `deskmat`.

pub mod input;
pub mod renderer;
pub mod runtime;
pub mod wayland;

pub use renderer::{DeskmatPlatform, LayerShellSoftwareWindow};
pub use runtime::{next_dispatch_timeout, LayerShellRuntime, OverlaySurfaceConfig};
pub use wayland::{
    create_bar_layer_surface, create_overlay_layer_surface, DeskmatWaylandState,
    SurfaceConfigureState,
};
