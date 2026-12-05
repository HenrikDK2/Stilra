//! A shared window for the window capture flows.
//!
//! `shared-window <app-id> <color> [plain|sub] [<w>x<h>]` maps a 320x240 (or
//! `<w>x<h>`) XRGB toplevel filled with `color`, with a 32x32 subsurface of value
//! 220 at (8, 8) unless `plain`, and prints
//! `window ready` once shown. Stdin lines: `x y w h value` paints that patch
//! of the toplevel, commits it with a frame callback, prints `patch committed`
//! and then `frame done` when the callback fires. `resize w h` changes the
//! buffer size within the original allocation; `q` exits.
use super::*;
use std::{io::BufRead, os::unix::fs::FileExt};

const CHILD_SIZE: i32 = 32;
const CHILD_VALUE: u8 = 220;

#[derive(Default)]
struct Window {
    configured: bool,
    frame_done: bool,
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let app_id = std::env::args().nth(2).ok_or("missing app id")?;
    let color: u8 = std::env::args().nth(3).ok_or("missing color")?.parse()?;
    let (_, globals, mut queue) = harness::connect::<Window>()?;
    let q = &queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let shm: wl_shm::WlShm = globals.bind(q, 1..=1, ())?;
    let subcompositor: wl_subcompositor::WlSubcompositor = globals.bind(q, 1..=1, ())?;
    let base: xdg_wm_base::XdgWmBase = globals.bind(q, 1..=1, ())?;
    let size = std::env::args().nth(5).unwrap_or_else(|| "320x240".into());
    let (width, height) = size.split_once('x').ok_or("expected <w>x<h>")?;
    let (width, height): (i32, i32) = (width.parse()?, height.parse()?);
    let mut stride = width * 4;

    let image_bytes = (stride * height) as usize;
    let child_bytes = (CHILD_SIZE * CHILD_SIZE * 4) as usize;
    let file = super::harness::shm_file(image_bytes + child_bytes)?;
    file.write_all_at(&vec![color; image_bytes], 0)?;
    file.write_all_at(&vec![CHILD_VALUE; child_bytes], image_bytes as u64)?;

    let pool = shm.create_pool(file.as_fd(), (image_bytes + child_bytes) as i32, q, ());
    let format = wl_shm::Format::Xrgb8888;
    let mut buffer = pool.create_buffer(0, width, height, stride, format, q, ());
    let child_buffer = pool.create_buffer(
        image_bytes as i32,
        CHILD_SIZE,
        CHILD_SIZE,
        CHILD_SIZE * 4,
        format,
        q,
        (),
    );

    let surface = compositor.create_surface(q, ());
    let xdg = base.get_xdg_surface(&surface, q, ());
    let toplevel = xdg.get_toplevel(q, ());
    toplevel.set_app_id(app_id);
    surface.commit();

    let mut window = Window::default();

    while !window.configured {
        queue.blocking_dispatch(&mut window)?;
    }

    // The subsurface state applies with the parent's first buffer commit.
    if std::env::args().nth(4).as_deref() != Some("plain") {
        let child = compositor.create_surface(q, ());
        let role = subcompositor.get_subsurface(&child, &surface, q, ());
        role.set_position(8, 8);
        child.attach(Some(&child_buffer), 0, 0);
        child.damage(0, 0, CHILD_SIZE, CHILD_SIZE);
        child.commit();
    }

    surface.attach(Some(&buffer), 0, 0);
    surface.damage(0, 0, width, height);
    wait_frame(&surface, &mut queue, &mut window)?;
    eprintln!("window ready");

    for line in std::io::stdin().lock().lines() {
        let line = line?;

        if line == "q" {
            break;
        }

        if let Some(size) = line.strip_prefix("resize ") {
            let (width, height) = size.split_once(' ').ok_or("expected width and height")?;
            let (width, height): (i32, i32) = (width.parse()?, height.parse()?);
            stride = width * 4;
            let bytes = (stride * height) as usize;

            if width <= 0 || height <= 0 || bytes > image_bytes {
                return Err("resize exceeds original buffer".into());
            }

            file.write_all_at(&vec![color; bytes], 0)?;
            buffer.destroy();
            buffer = pool.create_buffer(0, width, height, stride, format, q, ());
            surface.attach(Some(&buffer), 0, 0);
            surface.damage_buffer(0, 0, width, height);
            wait_frame(&surface, &mut queue, &mut window)?;
            continue;
        }

        let fields: Vec<i32> = line
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()?;

        let [left, top, width, height, value] = fields[..] else {
            return Err("expected x y width height value".into());
        };

        for row in top..top + height {
            let offset = (row * stride + left * 4) as u64;
            file.write_all_at(&vec![value as u8; width as usize * 4], offset)?;
        }

        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(left, top, width, height);
        wait_frame(&surface, &mut queue, &mut window)?;
    }

    toplevel.destroy();
    xdg.destroy();
    surface.destroy();
    queue.roundtrip(&mut window)?;

    Ok(())
}

/// Commit with a frame callback and block until it fires.
fn wait_frame(
    surface: &wl_surface::WlSurface,
    queue: &mut wayland_client::EventQueue<Window>,
    window: &mut Window,
) -> Result<(), Box<dyn std::error::Error>> {
    window.frame_done = false;
    surface.frame(&queue.handle(), ());
    surface.commit();
    queue.roundtrip(window)?;
    eprintln!("patch committed");

    while !window.frame_done {
        queue.blocking_dispatch(window)?;
    }

    eprintln!("frame done");

    Ok(())
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Window {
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

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Window {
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

impl Dispatch<xdg_surface::XdgSurface, ()> for Window {
    fn event(
        window: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg.ack_configure(serial);
            window.configured = true;
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for Window {
    fn event(
        window: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            window.frame_done = true;
        }
    }
}

delegate_noop!(Window: ignore wl_compositor::WlCompositor);
delegate_noop!(Window: ignore wl_shm::WlShm);
delegate_noop!(Window: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Window: ignore wl_buffer::WlBuffer);
delegate_noop!(Window: ignore wl_surface::WlSurface);
delegate_noop!(Window: ignore wl_subcompositor::WlSubcompositor);
delegate_noop!(Window: ignore wl_subsurface::WlSubsurface);
delegate_noop!(Window: ignore xdg_toplevel::XdgToplevel);
