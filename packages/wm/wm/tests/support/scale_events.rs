//! Protocol events for `scale_client`: output scale and logical size,
//! preferred scale, configures and pointer motion.
use super::scale_client::{Role, Scaled};
use super::*;
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1 as fractional_manager, wp_fractional_scale_v1 as fractional,
};

use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1 as xdg_output_manager, zxdg_output_v1 as xdg_output,
};

impl Dispatch<wl_output::WlOutput, ()> for Scaled {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_output::Event::Geometry { .. } => state.output_geometry = true,
            wl_output::Event::Mode {
                flags: wayland_client::WEnum::Value(flags),
                width,
                height,
                refresh,
            } if flags.contains(wl_output::Mode::Current)
                && width > 0
                && height > 0
                && refresh > 0 =>
            {
                state.output_mode = Some((width, height));
            }

            wl_output::Event::Scale { factor } => state.output_scale = factor,
            wl_output::Event::Name { name } => state.output_name = name,
            wl_output::Event::Description { description } => {
                state.output_description = description;
            }
            wl_output::Event::Done => {
                state.output_ready = state.output_geometry
                    && state.output_mode.is_some()
                    && state.output_scale > 0
                    && !state.output_name.is_empty()
                    && !state.output_description.is_empty()
                    && state.xdg_name == state.output_name
                    && state
                        .logical_output
                        .is_some_and(|(width, height)| width > 0 && height > 0);
            }
            _ => {}
        }
    }
}

impl Dispatch<xdg_output::ZxdgOutputV1, ()> for Scaled {
    fn event(
        state: &mut Self,
        _: &xdg_output::ZxdgOutputV1,
        event: xdg_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_output::Event::LogicalSize { width, height } => {
                state.logical_output = Some((width, height));
            }
            xdg_output::Event::Name { name } => {
                assert!(state.xdg_name.is_empty(), "xdg-output name sent again");
                state.xdg_name = name;
            }
            _ => {}
        }
    }
}

impl Dispatch<fractional::WpFractionalScaleV1, ()> for Scaled {
    fn event(
        state: &mut Self,
        _: &fractional::WpFractionalScaleV1,
        event: fractional::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let fractional::Event::PreferredScale { scale } = event {
            state.preferred = scale;
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, Role> for Scaled {
    fn event(
        state: &mut Self,
        _: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        role: &Role,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            let (width, height) = match role {
                Role::Popup => state.popup.map_or((0, 0), |rect| (rect.2, rect.3)),
                _ => state.size,
            };

            state.configure = Some((*role, serial, width, height));
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for Scaled {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Configure { width, height, .. } = event {
            state.size = (width, height);
        }
    }
}

impl Dispatch<xdg_popup::XdgPopup, ()> for Scaled {
    fn event(
        state: &mut Self,
        _: &xdg_popup::XdgPopup,
        event: xdg_popup::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_popup::Event::Configure {
            x,
            y,
            width,
            height,
        } = event
        {
            state.popup = Some((x, y, width, height));
        }
    }
}

impl Dispatch<layer::ZwlrLayerSurfaceV1, Role> for Scaled {
    fn event(
        state: &mut Self,
        _: &layer::ZwlrLayerSurfaceV1,
        event: layer::Event,
        role: &Role,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let layer::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            state.configure = Some((*role, serial, width as i32, height as i32));
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Scaled {
    fn event(
        _: &mut Self,
        base: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            base.pong(serial);
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Scaled {
    fn event(
        _: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let (x, y) = match event {
            wl_pointer::Event::Enter {
                surface_x,
                surface_y,
                ..
            } => (surface_x, surface_y),
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => (surface_x, surface_y),
            _ => return,
        };

        eprintln!("motion {x:.2} {y:.2}");
    }
}

impl Dispatch<wl_registry::WlRegistry, wayland_client::globals::GlobalListContents> for Scaled {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &wayland_client::globals::GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Scaled: ignore wl_compositor::WlCompositor);
delegate_noop!(Scaled: ignore wl_surface::WlSurface);
delegate_noop!(Scaled: ignore wl_shm::WlShm);
delegate_noop!(Scaled: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Scaled: ignore wl_buffer::WlBuffer);
delegate_noop!(Scaled: ignore wl_seat::WlSeat);
delegate_noop!(Scaled: ignore xdg_positioner::XdgPositioner);
delegate_noop!(Scaled: ignore shell::ZwlrLayerShellV1);
delegate_noop!(Scaled: ignore wp_viewporter::WpViewporter);
delegate_noop!(Scaled: ignore wp_viewport::WpViewport);
delegate_noop!(Scaled: ignore fractional_manager::WpFractionalScaleManagerV1);
delegate_noop!(Scaled: ignore xdg_output_manager::ZxdgOutputManagerV1);
