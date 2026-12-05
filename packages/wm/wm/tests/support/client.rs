//! A solid-color surface with protocol events on stderr for the interaction flows.
use std::{
    io::{Read, Write},
    os::fd::AsFd,
};

use wayland_client::protocol::wl_pointer;
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::GlobalListContents,
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_data_device, wl_data_device_manager,
        wl_data_offer, wl_data_source, wl_keyboard, wl_output, wl_region, wl_registry, wl_seat,
        wl_shm, wl_shm_pool, wl_subcompositor, wl_subsurface, wl_surface,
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
    offer: Option<wl_data_offer::WlDataOffer>,
    primary: primary_client::PrimarySide,
    serial: u32,
    popup: Option<(
        xdg_surface::XdgSurface,
        wl_surface::WlSurface,
        wl_buffer::WlBuffer,
    )>,
    busy: Vec<wl_buffer::WlBuffer>,
    done: bool,
    presentation_tag: u8,
}

mod blur_client;
mod capture_client;
mod capture_cursor_client;
mod capture_window;
mod client_events;
mod color_client;
mod control_client;
mod dmabuf_client;
mod effect_client;
mod foreign_client;
mod harness;
mod panel_client;
mod policy_client;
mod presentation_client;
mod primary_client;
mod screencopy_client;
mod share_client;
mod subsurface_client;
mod window_client;
#[expect(
    clippy::too_many_lines,
    clippy::similar_names,
    reason = "quality backlog: client setup"
)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mode = std::env::args().nth(1).unwrap();

    if mode.starts_with("capture-") {
        return capture_client::run(&mode);
    }

    if mode == "cursor-session" {
        return capture_cursor_client::run();
    }

    if mode.starts_with("screencopy-") {
        return screencopy_client::run(&mode);
    }

    if mode.starts_with("share-") {
        return share_client::run(&mode);
    }

    if mode.starts_with("policy-") {
        return policy_client::run(&mode);
    }

    if mode.starts_with("control-") {
        return control_client::run(&mode);
    }

    if mode.starts_with("foreign-") {
        return foreign_client::run(&mode);
    }

    if mode == "shared-window" {
        return window_client::run();
    }

    if mode == "blur" {
        return blur_client::run();
    }

    if mode == "panel" {
        return panel_client::run();
    }

    if mode.starts_with("color-") {
        return color_client::run(&mode);
    }

    let color: u8 = mode.parse()?;
    let (conn, g, mut queue) = harness::connect::<Client>()?;
    let q = &queue.handle();
    let comp = g.bind::<wl_compositor::WlCompositor, _, _>(q, 1..=4, ())?;
    let shm = g.bind::<wl_shm::WlShm, _, _>(q, 1..=1, ())?;
    let seat = g.bind::<wl_seat::WlSeat, _, _>(q, 1..=5, ())?;
    seat.get_keyboard(q, ());
    seat.get_pointer(q, ());
    let dm = g.bind::<wl_data_device_manager::WlDataDeviceManager, _, _>(q, 1..=3, ())?;
    let data_device = dm.get_data_device(&seat, q, ());
    let source = dm.create_data_source(q, ());
    source.offer("text/plain".into());
    let mut file = effect_client::pool_file()?;
    file.write_all(&vec![color; 320 * 240 * 4])?;
    let pool = shm.create_pool(file.as_fd(), 320 * 240 * 4, q, ());
    let format = effect_client::buffer_format(&file)?;
    let small = matches!(
        std::env::args().nth(2).as_deref(),
        Some("float" | "fixed" | "title" | "dialog" | "fullscreen-float")
    );
    let buffer = pool.create_buffer(
        0,
        if small { 80 } else { 320 },
        if small { 60 } else { 240 },
        1280,
        format,
        q,
        (),
    );
    let surface = comp.create_surface(q, ());

    if let Some(hint) = std::env::args()
        .nth(3)
        .filter(|arg| matches!(arg.as_str(), "async" | "vsync"))
    {
        presentation_client::set_hint(&g, &surface, q, &hint)?;
    }

    effect_client::region(&comp, &surface, q);
    let mut role = None;
    let mut layer = None;

    if color == 255 || std::env::args().nth(2).as_deref() == Some("patch") {
        layer = Some(effect_client::setup_layer(&g, &surface, q)?);
    } else {
        let base = g.bind::<xdg_wm_base::XdgWmBase, _, _>(q, 1..=1, ())?;
        let xdg = base.get_xdg_surface(&surface, q, ());
        let top = xdg.get_toplevel(q, ());

        if let Some(app_id) = std::env::args().nth(3) {
            if std::env::args().nth(2).as_deref() == Some("--app-id") {
                eprintln!("app {} {app_id}", std::process::id());
            }

            top.set_app_id(app_id);
        }

        if small {
            top.set_min_size(40, 30);
            top.set_max_size(120, 90);

            if std::env::args().nth(2).as_deref() == Some("fixed") {
                top.set_min_size(80, 60);
                top.set_max_size(80, 60);
            }
        }

        if matches!(
            std::env::args().nth(2).as_deref(),
            Some("fullscreen-initial" | "dma-fullscreen")
        ) {
            let output = g.bind::<wl_output::WlOutput, _, _>(q, 1..=1, ())?;
            top.set_fullscreen(Some(&output));
        }

        role = Some((base, xdg, top));
    }

    surface.frame(q, ());

    if std::env::args().nth(2).as_deref() != Some("pointer") {
        surface.commit();
    }

    let title = role
        .as_ref()
        .filter(|_| std::env::args().nth(2).as_deref() == Some("title"))
        .map(|(_, _, top)| (top.clone(), seat.clone()));
    let mut s = Client {
        dialog: None,
        title,
        layer: None,
        fullscreen: role
            .as_ref()
            .filter(|_| {
                std::env::args()
                    .nth(2)
                    .is_some_and(|mode| mode.starts_with("fullscreen"))
            })
            .map(|(_, _, top)| top.clone()),
        surface,
        buffer,
        data_device,
        source,
        offer: None,
        primary: primary_client::PrimarySide::bind(&g, q, &seat)?,
        serial: 0,
        popup: None,
        busy: Vec::new(),
        done: false,
        presentation_tag: 0,
    };

    if std::env::args().nth(2).as_deref() == Some("pointer") {
        client_events::point(&g, q, &mut queue, &mut s)?;
        return Ok(());
    }

    if std::env::args().nth(2).as_deref() == Some("presentation") {
        return presentation_client::run(&g, &mut queue, &mut s, role.unwrap());
    }

    while !s.done {
        queue.blocking_dispatch(&mut s)?;
    }

    if let Some(mode) = std::env::args().nth(2).filter(|m| m.starts_with("dma-")) {
        return dmabuf_client::exercise(
            &mode,
            &mut s,
            &g,
            &mut queue,
            &conn,
            role.as_ref().map(|(_, _, top)| top),
        );
    }

    if effect_client::patch_mode() {
        return effect_client::patches(&mut s, &mut queue, &file, &pool);
    }

    if std::env::args().nth(2).as_deref() == Some("dialog") {
        let (base, _, parent) = role.as_ref().unwrap();
        let child = comp.create_surface(q, ());
        let xdg = base.get_xdg_surface(&child, q, ());
        let top = xdg.get_toplevel(q, ());
        top.set_parent(Some(parent));
        let buf = pool.create_buffer(0, 40, 30, 1280, format, q, ());
        s.dialog = Some((child.clone(), buf, xdg));
        child.commit();
        s.done = false;

        while !s.done {
            queue.blocking_dispatch(&mut s)?;
        }
    }

    if std::env::args().nth(2).as_deref() == Some("paste") {
        s.paste(&conn)?;
    }

    if std::env::args().nth(2).as_deref() == Some("paste-primary") {
        s.paste_primary(&conn)?;
    }

    if std::env::args().nth(2).as_deref() == Some("popup") {
        let base = g.bind::<xdg_wm_base::XdgWmBase, _, _>(q, 1..=1, ())?;
        let parent = role.as_ref().map(|(_, xdg, _)| xdg);
        let pos = base.create_positioner(q, ());
        pos.set_size(8, 8);
        pos.set_anchor_rect(10, 10, 2, 2);
        pos.set_anchor(xdg_positioner::Anchor::BottomRight);
        pos.set_gravity(xdg_positioner::Gravity::BottomRight);
        let child = comp.create_surface(q, ());
        let xdg = base.get_xdg_surface(&child, q, ());
        let popup = xdg.get_popup(parent, &pos, q, ());

        if let Some(layer) = layer {
            layer.get_popup(&popup);
        }

        popup.grab(&seat, s.serial);
        let mut tile = harness::shm_file(256)?;
        tile.write_all(&[200; 256])?;
        let pool = shm.create_pool(tile.as_fd(), 256, q, ());
        let buf = pool.create_buffer(0, 8, 8, 32, wl_shm::Format::Xrgb8888, q, ());
        child.commit();
        s.popup = Some((xdg, child, buf));
        s.done = false;

        while !s.done {
            queue.blocking_dispatch(&mut s)?;
        }

        popup.destroy();
        s.done = false;

        while !s.done {
            queue.blocking_dispatch(&mut s)?;
        }
    }

    if std::env::args().nth(2).as_deref() == Some("sub") {
        subsurface_client::exercise(&g, &mut queue, &mut s, &comp, &shm)?;
    }

    if std::env::args().nth(2).as_deref() == Some("reopen") {
        let (base, xdg, top) = role.ok_or("expected toplevel")?;
        top.destroy();
        xdg.destroy();
        queue.roundtrip(&mut s)?;
        base.get_xdg_surface(&s.surface, q, ()).get_toplevel(q, ());
        s.surface.commit();
        s.done = false;

        while !s.done {
            queue.blocking_dispatch(&mut s)?;
        }
    }

    Ok(())
}
