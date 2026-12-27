//! A solid-color surface with protocol events on stderr for the interaction flows.
use std::{
    io::{Read, Write},
    os::fd::AsFd,
};

use wayland_client::protocol::wl_pointer;
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_data_device, wl_data_device_manager,
        wl_data_offer, wl_data_source, wl_keyboard, wl_output, wl_region, wl_registry, wl_seat,
        wl_shm, wl_shm_pool, wl_subcompositor, wl_subsurface, wl_surface, wl_touch,
    },
};

use wayland_protocols::xdg::shell::client::{
    xdg_popup, xdg_positioner, xdg_surface, xdg_toplevel, xdg_wm_base,
};

use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer,
};

use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1, zwlr_virtual_pointer_v1,
};

struct Client {
    dialog: Option<(
        wl_surface::WlSurface,
        wl_buffer::WlBuffer,
        xdg_surface::XdgSurface,
    )>,
    title: Option<(xdg_toplevel::XdgToplevel, wl_seat::WlSeat)>,
    layer: Option<layer::ZwlrLayerSurfaceV1>,
    fullscreen: Option<xdg_toplevel::XdgToplevel>,
    surface: wl_surface::WlSurface,
    buffer: wl_buffer::WlBuffer,
    data_device: wl_data_device::WlDataDevice,
    source: wl_data_source::WlDataSource,
    transfers: selection::Exchange,
    offer: Option<wl_data_offer::WlDataOffer>,
    drag_offer: Option<wl_data_offer::WlDataOffer>,
    uri_manager: Option<wl_data_device_manager::WlDataDeviceManager>,
    primary: primary_client::PrimarySide,
    serial: u32,
    popup: Option<(
        xdg_surface::XdgSurface,
        wl_surface::WlSurface,
        wl_buffer::WlBuffer,
    )>,
    busy: Vec<wl_buffer::WlBuffer>,
    done: bool,
    feedback: presentation_client::Feedback,
    follow: Option<resize_client::Follow>,
    layout_probe: Option<client_events::LayoutProbe>,
}

mod activation_client;
mod bell_client;
mod blur_client;
mod capture_client;
mod capture_cursor_client;
mod capture_window;
mod client_clipboard;
mod client_events;
mod color_client;
mod content_type_client;
mod control_client;
mod cursor_surface_client;
mod decoration_client;
mod dialog_client;
mod dmabuf_client;
mod drm_lease_client;
mod effect_client;
mod foreign_client;
mod foreign_export_client;
mod geometry_client;
mod harness;
mod icon_client;
mod idle_client;
mod ime_client;
mod input_client;
mod modes;
mod open_client;
mod panel_client;
mod panel_color_client;
mod policy_client;
mod popup_client;
mod presentation_client;
mod primary_client;
mod progress;
mod protocols_client;
mod resize_client;
mod scale_client;
mod scale_events;
mod screencopy_client;
mod security_client;
mod selection;
mod share_client;
mod single_pixel_client;
mod solid_window;
mod subsurface_client;
mod tag_client;
mod toplevel_drag_client;
mod window_client;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mode = std::env::args().nth(1).unwrap_or_default();

    match modes::run(&mode) {
        Some(result) => result,
        None => solid_window::run(mode.parse()?),
    }
}
