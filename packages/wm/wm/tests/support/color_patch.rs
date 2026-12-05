#[path = "../../../wm-bench/src/content.rs"]
mod content;
use super::*;
use std::{
    io::{BufRead, Write},
    os::fd::AsFd,
};

use wayland_client::{
    EventQueue,
    globals::GlobalList,
    protocol::{wl_buffer, wl_callback, wl_shm, wl_shm_pool},
};

use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

delegate_noop!(Probe: ignore wl_buffer::WlBuffer);
delegate_noop!(Probe: ignore wl_shm::WlShm);
delegate_noop!(Probe: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Probe: ignore xdg_toplevel::XdgToplevel);
impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Probe {
    fn event(
        _: &mut Self,
        o: &xdg_wm_base::XdgWmBase,
        e: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            o.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Probe {
    fn event(
        s: &mut Self,
        o: &xdg_surface::XdgSurface,
        e: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = e {
            o.ack_configure(serial);
            s.configured = true;
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for Probe {
    fn event(
        s: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        s.shown = true;
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
#[expect(
    clippy::similar_names,
    reason = "quality backlog: distinguish local bindings"
)]
#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
pub(super) fn run(
    mode: &str,
    g: GlobalList,
    mut queue: EventQueue<Probe>,
    manager: manager::WpColorManagerV1,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let mut probe = Probe::default();
    let comp = g.bind::<wl_compositor::WlCompositor, _, _>(q, 1..=4, ())?;
    let shm = g.bind::<wl_shm::WlShm, _, _>(q, 1..=1, ())?;
    let base = g.bind::<xdg_wm_base::XdgWmBase, _, _>(q, 1..=1, ())?;
    let wl = comp.create_surface(q, ());
    let xdg = base.get_xdg_surface(&wl, q, ());
    let _top = xdg.get_toplevel(q, ());

    let image = if mode == "color-patch-copy" {
        manager
            .get_surface_feedback(&wl, q, ())
            .get_preferred(q, ())
    } else {
        let c = manager.create_parametric_creator(q, ());
        c.set_tf_named(manager::TransferFunction::St2084Pq);
        c.set_primaries_named(manager::Primaries::Bt2020);
        c.create(q, ())
    };
    queue.roundtrip(&mut probe)?;
    let managed = manager.get_surface(&wl, q, ());
    managed.set_image_description(&image, manager::RenderIntent::Perceptual);
    wl.commit();

    while !probe.configured {
        queue.blocking_dispatch(&mut probe)?;
    }

    let big = std::env::var_os("WM_BENCH_COMPOSE").is_some();
    let bench = mode == "color-patch-bench";

    let (w, h) = if bench {
        let size = std::env::var("WM_BENCH_SIZE")?;
        let (w, h) = size.split_once('x').ok_or("invalid benchmark size")?;
        (w.parse()?, h.parse()?)
    } else if big {
        (5120, 1440)
    } else {
        (320, 240)
    };
    let path = std::path::Path::new(&std::env::var("XDG_RUNTIME_DIR")?).join("hdr-shm");
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&path)?;
    std::fs::remove_file(path)?;
    let kind = std::env::var("WM_BENCH_CONTENT").unwrap_or_else(|_| "video".into());
    let realistic = (bench
        || (big
            && matches!(
                mode,
                "color-patch-direct" | "color-patch-copy" | "color-patch-dense"
            )))
        && kind != "synthetic-patch";
    let offsets = content::offsets(&kind, realistic);
    let rows = h as usize + offsets.iter().max().unwrap();

    if realistic {
        let format = if mode == "color-patch-dense" {
            "pq-alpha"
        } else {
            "pq"
        };
        content::draw(&file, &kind, w as usize, rows, content::seed()?, format)?;
    } else {
        let mut row = Vec::with_capacity(w as usize * 4);
        let uniform = matches!(mode, "color-patch-uniform" | "color-patch-uniform-argb");

        for x in 0..w {
            let code = if x < w / 2 || uniform { 594u32 } else { 769 };

            let word = if mode == "color-patch-copy" && x >= w / 2 {
                (x as u32 & 1023) << 20 | code << 10 | 57
            } else {
                code << 20 | code << 10 | code
            };

            let word = if mode == "color-patch-dense" {
                let c = 100 + (x as u32 & 127);
                (1 << 30) | (c << 20) | (c << 10) | c
            } else if mode == "color-patch-alpha" {
                if (40..80).contains(&x) {
                    0
                } else if (80..120).contains(&x) {
                    let c = code / 3;
                    (1 << 30) | (c << 20) | (c << 10) | c
                } else {
                    word | 3 << 30
                }
            } else if uniform {
                word | 3 << 30
            } else {
                word
            };
            row.extend_from_slice(&word.to_le_bytes());
        }

        for y in 0..h {
            if uniform && y == h / 2 {
                row.as_chunks_mut::<4>().0.fill((3u32 << 30).to_le_bytes());
            }

            file.write_all(&row)?;
        }
    }

    let pool = shm.create_pool(file.as_fd(), w * rows as i32 * 4, q, ());
    let format = if matches!(
        mode,
        "color-patch-alpha" | "color-patch-dense" | "color-patch-uniform-argb"
    ) {
        wl_shm::Format::Argb2101010
    } else {
        wl_shm::Format::Xrgb2101010
    };
    let buffers: Vec<_> = offsets
        .iter()
        .map(|y| pool.create_buffer(*y as i32 * w * 4, w, h, w * 4, format, q, ()))
        .collect();
    let mut frames = buffers.iter().cycle();
    let mut commands = std::io::stdin().lock().lines();

    loop {
        probe.shown = false;
        wl.attach(frames.next(), 0, 0);
        wl.damage(0, 0, w, h);
        wl.frame(q, ());
        let stamp = bench.then(stilra_sys::time::monotonic_ns);
        wl.commit();

        if let Some(stamp) = stamp {
            println!("commit {stamp}");
        }

        while !probe.shown {
            queue.blocking_dispatch(&mut probe)?;
        }

        if bench {
            continue;
        }

        eprintln!("patch shown");

        if commands.next().transpose()?.is_none() {
            break;
        }
    }

    Ok(())
}
