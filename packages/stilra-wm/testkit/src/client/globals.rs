//! Optional globals the compositor's unit cases use. Their `Dispatch` impls must live
//! beside `Handlers`.

use super::Handlers;
use stilra_wlclient::noop_core;
use wayland_protocols::{
    wp::viewporter::client::{wp_viewport, wp_viewporter},
    xdg::toplevel_icon::v1::client::{xdg_toplevel_icon_manager_v1, xdg_toplevel_icon_v1},
};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

pub type IconManager = xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1;
pub type Shell = zwlr_layer_shell_v1::ZwlrLayerShellV1;
pub type Viewporter = wp_viewporter::WpViewporter;

noop_core!(Handlers: IconManager, xdg_toplevel_icon_v1::XdgToplevelIconV1);
noop_core!(Handlers: Shell, zwlr_layer_surface_v1::ZwlrLayerSurfaceV1);
noop_core!(Handlers: Viewporter, wp_viewport::WpViewport);
