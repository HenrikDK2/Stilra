//! A layer surface filled by a `wp_single_pixel_buffer_v1` buffer stretched with
//! `wp_viewport`, driven by stdin commands: `color <r> <g> <b> <a>` (32-bit
//! premultiplied channels) attaches a new buffer; `alpha <factor>` sets the
//! `wp_alpha_modifier_v1` multiplier, `alpha-destroy` removes the modifier, and
//! `viewport <width> <height>` changes the destination of the attached pixel.
//! Each command prints `solid applied` once the compositor has processed it.
use super::*;
use std::io::BufRead;
use wayland_protocols::wp::alpha_modifier::v1::client::{
    wp_alpha_modifier_surface_v1 as modifier, wp_alpha_modifier_v1 as alpha_manager,
};

use single_pixel::wp_single_pixel_buffer_manager_v1 as manager;
use wayland_protocols::wp::single_pixel_buffer::v1::client as single_pixel;
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};

const SIZE: i32 = 100;

struct Solid {
    size: Option<(u32, u32)>,
}

delegate_noop!(Solid: ignore wl_compositor::WlCompositor);
delegate_noop!(Solid: ignore wl_buffer::WlBuffer);
delegate_noop!(Solid: ignore wl_surface::WlSurface);
delegate_noop!(Solid: ignore shell::ZwlrLayerShellV1);
delegate_noop!(Solid: ignore manager::WpSinglePixelBufferManagerV1);
delegate_noop!(Solid: ignore wp_viewporter::WpViewporter);
delegate_noop!(Solid: ignore wp_viewport::WpViewport);
delegate_noop!(Solid: ignore alpha_manager::WpAlphaModifierV1);
delegate_noop!(Solid: ignore modifier::WpAlphaModifierSurfaceV1);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Solid {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<layer::ZwlrLayerSurfaceV1, ()> for Solid {
    fn event(
        solid: &mut Self,
        role: &layer::ZwlrLayerSurfaceV1,
        event: layer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let layer::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            role.ack_configure(serial);
            solid.size = Some((width, height));
        }
    }
}

pub fn run(full: bool) -> Result<(), Box<dyn std::error::Error>> {
    let (_, globals, mut queue) = harness::connect::<Solid>()?;
    let handle = &queue.handle();
    let compositor = globals.bind::<wl_compositor::WlCompositor, _, _>(handle, 1..=4, ())?;
    let shell = globals.bind::<shell::ZwlrLayerShellV1, _, _>(handle, 1..=4, ())?;
    let viewporter = globals.bind::<wp_viewporter::WpViewporter, _, _>(handle, 1..=1, ())?;
    let pixels = globals.bind::<manager::WpSinglePixelBufferManagerV1, _, _>(handle, 1..=1, ())?;

    let alpha = globals.bind::<alpha_manager::WpAlphaModifierV1, _, _>(handle, 1..=1, ())?;
    let surface = compositor.create_surface(handle, ());
    let mut modifier = Some(alpha.get_surface(&surface, handle, ()));
    let role = shell.get_layer_surface(
        &surface,
        None,
        shell::Layer::Top,
        "solid".into(),
        handle,
        (),
    );

    if full {
        role.set_size(0, 0);
        role.set_anchor(
            layer::Anchor::Left | layer::Anchor::Top | layer::Anchor::Right | layer::Anchor::Bottom,
        );
    } else {
        role.set_size(SIZE as u32, SIZE as u32);
        role.set_anchor(layer::Anchor::Left | layer::Anchor::Top);
        role.set_margin(70, 0, 0, 110);
    }

    let viewport = viewporter.get_viewport(&surface, handle, ());
    surface.commit();

    let mut solid = Solid { size: None };

    while solid.size.is_none() {
        queue.blocking_dispatch(&mut solid)?;
    }

    let (width, height) = solid.size.unwrap_or_default();
    let (mut width, mut height) = (i32::try_from(width)?, i32::try_from(height)?);
    viewport.set_destination(width, height);
    eprintln!("solid configured");

    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let mut words = line.split_whitespace();
        let command = words.next().unwrap_or_default();
        let channels: Vec<u32> = words.map(str::parse).collect::<Result<_, _>>()?;

        match (command, channels.as_slice()) {
            ("color", &[r, g, b, a]) => {
                let buffer = pixels.create_u32_rgba_buffer(r, g, b, a, handle, ());
                surface.attach(Some(&buffer), 0, 0);
                surface.damage(0, 0, width, height);
                surface.commit();
                buffer.destroy();
            }
            ("alpha", &[factor]) => {
                modifier.as_ref().unwrap().set_multiplier(factor);
                surface.commit();
            }
            ("alpha-destroy", []) => {
                modifier.take().unwrap().destroy();
                surface.commit();
            }
            ("viewport", &[next_width, next_height]) => {
                (width, height) = (next_width.try_into()?, next_height.try_into()?);
                viewport.set_destination(width, height);
                surface.commit();
            }
            _ => return Err(format!("unknown command {line}").into()),
        }

        queue.roundtrip(&mut solid)?;
        eprintln!("solid applied");
    }

    Ok(())
}
