#[path = "../../../../bench/src/content.rs"]
mod content;
use super::*;
use std::{
    io::{BufRead, Write},
    os::fd::AsFd,
};
use stilra_wlclient::{noop_core, xdg_ping};

use wayland_client::{
    EventQueue,
    globals::GlobalList,
    protocol::{wl_buffer, wl_callback, wl_shm, wl_shm_pool},
};

use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

noop_core!(
    Probe: wl_buffer::WlBuffer, wl_shm::WlShm, wl_shm_pool::WlShmPool, xdg_toplevel::XdgToplevel
);
xdg_ping!(Probe);

impl Dispatch<xdg_surface::XdgSurface, ()> for Probe {
    fn event(
        state: &mut Self,
        xdg_surface: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg_surface.ack_configure(serial);
            state.configured = true;
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.shown = true;
    }
}

/// What the buffer shows: `mode` picks the pixels, the environment their size and scene.
struct Picture<'a> {
    mode: &'a str,
    width: i32,
    height: i32,
    /// Scene of a realistic picture, or none for the two-tone test pattern.
    scene: Option<String>,
    /// First row of each frame within the drawn scene.
    offsets: Vec<usize>,
}

impl<'a> Picture<'a> {
    /// `WM_PATCH_SIZE=WIDTHxHEIGHT` sizes the patch; `direct`, `copy` and `dense` then draw
    /// realistic content, as a real client of that size would.
    fn from_env(mode: &'a str) -> Result<Self, Box<dyn std::error::Error>> {
        let size = match std::env::var("WM_PATCH_SIZE") {
            Ok(size) => {
                let (width, height) = size
                    .split_once('x')
                    .ok_or("WM_PATCH_SIZE takes WIDTHxHEIGHT")?;
                Some((width.parse()?, height.parse()?))
            }
            Err(_) => None,
        };
        let kind = std::env::var("WM_BENCH_CONTENT").unwrap_or_else(|_| "video".into());
        let realistic = size.is_some()
            && matches!(
                mode,
                "color-patch-direct" | "color-patch-copy" | "color-patch-dense"
            )
            && kind != "synthetic-patch";
        let (width, height) = size.unwrap_or((320, 240));

        Ok(Self {
            mode,
            width,
            height,
            offsets: content::offsets(&kind, realistic),
            scene: realistic.then_some(kind),
        })
    }

    /// Rows of all frames together.
    fn rows(&self) -> usize {
        self.height as usize + self.offsets.iter().max().unwrap()
    }

    fn uniform(&self) -> bool {
        matches!(
            self.mode,
            "color-patch-uniform" | "color-patch-uniform-argb"
        )
    }

    fn format(&self) -> wl_shm::Format {
        if matches!(
            self.mode,
            "color-patch-alpha" | "color-patch-dense" | "color-patch-uniform-argb"
        ) {
            wl_shm::Format::Argb2101010
        } else {
            wl_shm::Format::Xrgb2101010
        }
    }

    fn draw(&self, file: &mut std::fs::File) -> Result<(), Box<dyn std::error::Error>> {
        let Some(scene) = &self.scene else {
            return Ok(self.draw_pattern(file)?);
        };
        let format = if self.mode == "color-patch-dense" {
            "pq-alpha"
        } else {
            "pq"
        };
        content::draw(
            &*file,
            scene,
            self.width as usize,
            self.rows(),
            content::seed()?,
            format,
        )?;

        Ok(())
    }

    fn draw_pattern(&self, file: &mut std::fs::File) -> std::io::Result<()> {
        let mut row: Vec<u8> = (0..self.width)
            .flat_map(|x| self.pattern(x).to_le_bytes())
            .collect();

        for y in 0..self.height {
            if self.uniform() && y == self.height / 2 {
                row.as_chunks_mut::<4>().0.fill((3u32 << 30).to_le_bytes());
            }

            file.write_all(&row)?;
        }

        Ok(())
    }

    /// The 2:10:10:10 pixel of column `x`: gray, with a brighter right half.
    fn pattern(&self, x: i32) -> u32 {
        let gray = |alpha: u32, code: u32| alpha << 30 | code << 20 | code << 10 | code;
        let left = x < self.width / 2;
        let code = if left || self.uniform() { 594 } else { 769 };

        match self.mode {
            "color-patch-copy" if !left => (x as u32 & 1023) << 20 | code << 10 | 57,
            "color-patch-dense" => gray(1, 100 + (x as u32 & 127)),
            "color-patch-alpha" if (40..80).contains(&x) => 0,
            "color-patch-alpha" if (80..120).contains(&x) => gray(1, code / 3),
            "color-patch-alpha" => gray(3, code),
            _ if self.uniform() => gray(3, code),
            _ => gray(0, code),
        }
    }
}

pub(super) fn run(
    mode: &str,
    globals: GlobalList,
    mut queue: EventQueue<Probe>,
    manager: manager::WpColorManagerV1,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let mut probe = Probe::default();
    let compositor = globals.bind::<wl_compositor::WlCompositor, _, _>(q, 1..=4, ())?;
    let shm = globals.bind::<wl_shm::WlShm, _, _>(q, 1..=1, ())?;
    let base = globals.bind::<xdg_wm_base::XdgWmBase, _, _>(q, 1..=1, ())?;
    let surface = compositor.create_surface(q, ());
    let _top = base.get_xdg_surface(&surface, q, ()).get_toplevel(q, ());

    let image = if mode == "color-patch-copy" {
        manager
            .get_surface_feedback(&surface, q, ())
            .get_preferred(q, ())
    } else {
        let c = manager.create_parametric_creator(q, ());
        c.set_tf_named(manager::TransferFunction::St2084Pq);
        c.set_primaries_named(manager::Primaries::Bt2020);
        c.create(q, ())
    };

    probe.ready(&mut queue, &image)?;
    let colored = manager.get_surface(&surface, q, ());
    colored.set_image_description(&image, manager::RenderIntent::Perceptual);
    surface.commit();

    while !probe.configured {
        queue.blocking_dispatch(&mut probe)?;
    }

    let picture = Picture::from_env(mode)?;
    crate::harness::image_bytes(picture.width, picture.height)?;
    let size = crate::harness::image_bytes(picture.width, picture.rows().try_into()?)?;
    let (width, height, stride) = (picture.width, picture.height, picture.width * 4);
    let mut file = crate::harness::shm_file(size)?;
    picture.draw(&mut file)?;
    let pool = shm.create_pool(file.as_fd(), size as i32, q, ());
    let frames: Vec<_> = picture
        .offsets
        .iter()
        .map(|&row| {
            let offset = row as i32 * stride;
            pool.create_buffer(offset, width, height, stride, picture.format(), q, ())
        })
        .collect();
    let mut frames = frames.iter().cycle();
    let mut commands = std::io::stdin().lock().lines();

    loop {
        probe.shown = false;
        surface.attach(frames.next(), 0, 0);
        surface.damage(0, 0, width, height);
        surface.frame(q, ());
        surface.commit();

        while !probe.shown {
            queue.blocking_dispatch(&mut probe)?;
        }

        eprintln!("patch shown");

        if commands.next().transpose()?.is_none() {
            break;
        }
    }

    Ok(())
}
