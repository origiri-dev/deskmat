//! Layer surface management for Wayland Layer Shell.

use smithay_client_toolkit::compositor::CompositorState;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerSurface,
};
use smithay_client_toolkit::shell::WaylandSurface;
use wayland_client::protocol::wl_output::WlOutput;
use wayland_client::QueueHandle;

use deskmat_core::config::{AnchorPosition, BarConfig};

use crate::wayland::state::DeskmatWaylandState;

/// Create a new layer surface for the shell bar.
pub fn create_bar_layer_surface(
    compositor: &CompositorState,
    layer_shell: &LayerShell,
    output: Option<&WlOutput>,
    config: &BarConfig,
    qh: &QueueHandle<DeskmatWaylandState>,
) -> LayerSurface {
    let surface = compositor.create_surface(qh);

    let layer_surface =
        layer_shell.create_layer_surface(qh, surface, Layer::Top, Some("deskmat-bar"), output);

    let anchor = match config.position {
        AnchorPosition::Top => Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
        AnchorPosition::Bottom => Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
        AnchorPosition::Left => Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM,
        AnchorPosition::Right => Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM,
    };

    layer_surface.set_anchor(anchor);
    layer_surface.set_size(0, config.height);
    layer_surface.set_margin(
        config.margin_top,
        config.margin_right,
        config.margin_bottom,
        config.margin_left,
    );

    if config.exclusive_zone {
        layer_surface
            .set_exclusive_zone(config.height as i32 + config.margin_top + config.margin_bottom);
    }

    layer_surface.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer_surface.commit();

    layer_surface
}

/// Create an overlay layer surface suitable for popovers such as the app launcher.
pub fn create_overlay_layer_surface(
    compositor: &CompositorState,
    layer_shell: &LayerShell,
    output: Option<&WlOutput>,
    namespace: &str,
    width: u32,
    height: u32,
    margin_top: i32,
    margin_left: i32,
    qh: &QueueHandle<DeskmatWaylandState>,
) -> LayerSurface {
    let surface = compositor.create_surface(qh);

    let layer_surface =
        layer_shell.create_layer_surface(qh, surface, Layer::Overlay, Some(namespace), output);

    layer_surface.set_anchor(Anchor::TOP | Anchor::LEFT);
    layer_surface.set_size(width, height);
    layer_surface.set_margin(margin_top, 0, 0, margin_left);
    layer_surface.set_exclusive_zone(0);
    layer_surface.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
    layer_surface.commit();

    layer_surface
}
