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
use stilra_wlclient::{ignore_registry, noop_core, xdg_ping};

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
    let mut image = Image::new(width, height, color)?;
    let limit = image.pixels.len();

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
        let (child_buffer, _file) = harness::solid_buffer(
            &globals,
            q,
            CHILD_SIZE as u32,
            CHILD_SIZE as u32,
            wl_shm::Format::Xrgb8888,
            u32::from_ne_bytes([CHILD_VALUE; 4]),
        )?;
        let child = compositor.create_surface(q, ());
        let role = subcompositor.get_subsurface(&child, &surface, q, ());
        role.set_position(8, 8);
        child.attach(Some(&child_buffer), 0, 0);
        child.damage(0, 0, CHILD_SIZE, CHILD_SIZE);
        child.commit();
    }

    image.attach(&surface, &shm, q)?;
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
            if harness::image_bytes(width, height)? > limit {
                return Err("resize exceeds original buffer".into());
            }

            image = Image::new(width, height, color)?;
            image.attach(&surface, &shm, q)?;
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

        image.patch(left, top, width, height, value.try_into()?)?;
        image.attach(&surface, &shm, q)?;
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

ignore_registry!(Window);

xdg_ping!(Window);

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

noop_core!(
    Window: wl_compositor::WlCompositor, wl_shm::WlShm, wl_shm_pool::WlShmPool,
    wl_surface::WlSurface, wl_subcompositor::WlSubcompositor, wl_subsurface::WlSubsurface,
    xdg_toplevel::XdgToplevel
);

struct Image {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}

impl Image {
    fn new(width: i32, height: i32, color: u8) -> std::io::Result<Self> {
        Ok(Self {
            width,
            height,
            pixels: vec![color; harness::image_bytes(width, height)?],
        })
    }

    fn patch(&mut self, x: i32, y: i32, w: i32, h: i32, value: u8) -> Result<(), &'static str> {
        if x < 0 || y < 0 || w <= 0 || h <= 0 || x > self.width - w || y > self.height - h {
            return Err("patch outside buffer");
        }

        for row in y..y + h {
            let start = ((row * self.width + x) * 4) as usize;
            self.pixels[start..start + w as usize * 4].fill(value);
        }

        Ok(())
    }

    // Every commit gets independent storage. A frame callback never authorizes a write.
    fn snapshot(&self) -> std::io::Result<std::fs::File> {
        let file = harness::shm_file(self.pixels.len())?;
        file.write_all_at(&self.pixels, 0)?;
        Ok(file)
    }

    fn attach(
        &self,
        surface: &wl_surface::WlSurface,
        shm: &wl_shm::WlShm,
        handle: &QueueHandle<Window>,
    ) -> std::io::Result<()> {
        let file = self.snapshot()?;
        let pool = shm.create_pool(file.as_fd(), self.pixels.len() as i32, handle, ());
        let buffer = pool.create_buffer(
            0,
            self.width,
            self.height,
            self.width * 4,
            wl_shm::Format::Xrgb8888,
            handle,
            (),
        );
        pool.destroy();
        surface.attach(Some(&buffer), 0, 0);
        Ok(())
    }
}

harness::destroy_released!(Window);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_release_keeps_each_committed_image_immutable() {
        let mut image = Image::new(2, 1, 7).unwrap();
        let mut held = Vec::new();

        for color in 8..12 {
            held.push(image.snapshot().unwrap());
            image.patch(1, 0, 1, 1, color).unwrap();
        }

        for (index, file) in held.iter().enumerate() {
            let mut row = [0; 8];
            file.read_exact_at(&mut row, 0).unwrap();
            assert_eq!(row[..4], [7; 4]);
            assert_eq!(row[4..], [7 + index as u8; 4]);
        }

        assert!(image.patch(1, 0, i32::MAX, 1, 0).is_err());
        assert!(image.patch(-1, 0, 1, 1, 0).is_err());
        assert!(Image::new(i32::MAX, 2, 0).is_err());
    }
}
