//! Output capture client over wlr-screencopy for the screencopy flows.
//!
//! `screencopy-shm|screencopy-sealed|screencopy-dmabuf|screencopy-small OUT` binds the
//! manager, learns the output size from a probe frame, prints `capture ready <w> <h>`, then
//! reads stdin lines:
//! `c` copies the output, `f` copies it with damage, `r X Y W H` copies a region with
//! damage; each prints `captured <seq> rects=<x,y,w,h;...>` and writes the buffer as raw RGB
//! to `OUT` (skipped for `-`); `s N` picks buffer number N (default 0) for later copies; `x`
//! exits. Buffers are reused per size and number, so damage is per buffer. `screencopy-small`
//! always attaches a 16x16 buffer. `screencopy-hdr` attaches XRGB2101010 buffers, prints
//! `hdr offered <true|false>` after `capture ready`, and writes each pixel as three
//! little-endian 16-bit codes (red, green, blue; 10 bits used).
use super::*;
use std::{fs::File, io::BufRead, os::unix::fs::FileExt};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_v1 as dmabuf,
};

use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1 as frame, zwlr_screencopy_manager_v1 as manager,
};

use stilra_sys::{dmabuf::Udmabuf, memory::OutputMemory};

const XR24: u32 = u32::from_le_bytes(*b"XR24");

/// What the frame reported before `ready` or `failed`.
#[derive(PartialEq)]
enum Outcome {
    Pending,
    Ready,
    Failed,
}

#[derive(Default)]
struct Screencopy {
    /// Size announced by the `buffer` event: width, height, stride.
    shm: Option<(u32, u32, u32)>,
    dmabuf: Option<(u32, u32, u32)>,
    buffer_done: bool,
    /// The frame announced an XRGB2101010 buffer.
    hdr: bool,
    damage: Vec<(u32, u32, u32, u32)>,
    outcome: Option<Outcome>,
}

/// A buffer and the memory behind it.
struct Held {
    size: (u32, u32),
    number: usize,
    file: File,
    buffer: wl_buffer::WlBuffer,
}

pub fn run(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(2).ok_or("missing output path")?;
    let (_, globals, mut queue) = harness::connect::<Screencopy>()?;
    let handle = &queue.handle();
    let output: wl_output::WlOutput = globals.bind(handle, 1..=4, ())?;
    let manager: manager::ZwlrScreencopyManagerV1 = globals.bind(handle, 3..=3, ())?;
    let mut state = Screencopy::default();

    let probe = manager.capture_output(0, &output, handle, ());
    announce(&mut queue, &mut state)?;
    probe.destroy();

    let (width, height, _) = state.shm.ok_or("no buffer event")?;
    assert!(
        mode != "screencopy-dmabuf" || state.dmabuf.is_some(),
        "linux_dmabuf event missing"
    );
    eprintln!("capture ready {width} {height}");

    if mode == "screencopy-hdr" {
        eprintln!("hdr offered {}", state.hdr);
    }

    let mut held: Vec<Held> = Vec::new();
    let mut seq = 0;
    let mut number = 0;

    for command in std::io::stdin().lock().lines() {
        let command = command?;
        let mut words = command.split_whitespace();

        let frame = match words.next() {
            Some("x") => break,
            Some("s") => {
                number = words.next().unwrap_or("0").parse()?;
                continue;
            }
            Some("c" | "f") => manager.capture_output(0, &output, handle, ()),
            Some("r") => {
                let [x, y, w, h] = [(); 4].map(|()| words.next().unwrap_or("0").parse().unwrap());
                manager.capture_output_region(0, &output, x, y, w, h, handle, ())
            }
            other => return Err(format!("unknown command {other:?}").into()),
        };

        announce(&mut queue, &mut state)?;

        // A frame that cannot be captured fails before it describes any buffer.
        if state.outcome == Some(Outcome::Failed) {
            frame.destroy();
            eprintln!("capture requested");
            eprintln!("capture failed");
            continue;
        }

        let size = match (mode, state.shm, state.dmabuf) {
            ("screencopy-small", ..) => (16, 16),
            ("screencopy-dmabuf", _, Some((_, w, h))) => (w, h),
            (_, Some((w, h, _)), _) => (w, h),
            _ => return Err("no buffer event".into()),
        };

        let index = match held
            .iter()
            .position(|buffer| buffer.size == size && buffer.number == number)
        {
            Some(index) => index,
            None => {
                held.push(allocate(mode, &globals, handle, size, number)?);
                held.len() - 1
            }
        };

        let buffer = &held[index].buffer;

        if command.starts_with('c') {
            frame.copy(buffer);
        } else {
            frame.copy_with_damage(buffer);
        }

        state.outcome = Some(Outcome::Pending);
        state.damage.clear();

        // The compositor has seen the request once the roundtrip returns.
        queue.roundtrip(&mut state)?;
        eprintln!("capture requested");

        while state.outcome == Some(Outcome::Pending) {
            queue.blocking_dispatch(&mut state)?;
        }

        frame.destroy();

        if state.outcome == Some(Outcome::Failed) {
            eprintln!("capture failed");
            continue;
        }

        seq += 1;

        if out != "-" {
            write_rgb(&held[index].file, size, &out, mode == "screencopy-hdr")?;
        }

        let rects: Vec<String> = state
            .damage
            .iter()
            .map(|(x, y, w, h)| format!("{x},{y},{w},{h}"))
            .collect();
        eprintln!("captured {seq} rects={}", rects.join(";"));
    }

    manager.destroy();
    queue.roundtrip(&mut state)?;

    Ok(())
}

/// Wait for the frame's buffer description.
fn announce(
    queue: &mut wayland_client::EventQueue<Screencopy>,
    state: &mut Screencopy,
) -> Result<(), Box<dyn std::error::Error>> {
    state.shm = None;
    state.dmabuf = None;
    state.hdr = false;
    state.buffer_done = false;
    state.outcome = None;

    while !state.buffer_done && state.outcome.is_none() {
        queue.blocking_dispatch(state)?;
    }

    Ok(())
}

/// Create a buffer of `size` in the memory kind `mode` asks for.
fn allocate(
    mode: &str,
    globals: &wayland_client::globals::GlobalList,
    handle: &QueueHandle<Screencopy>,
    size: (u32, u32),
    number: usize,
) -> Result<Held, Box<dyn std::error::Error>> {
    let (width, height) = size;
    let len = width as usize * height as usize * 4;
    let stride = width as i32 * 4;

    if mode == "screencopy-dmabuf" {
        let (_, memory) = OutputMemory::wayland_pool(len)?;
        let fd = Udmabuf::open()?.create(memory.as_fd(), 0, len as u64)?;
        let manager: dmabuf::ZwpLinuxDmabufV1 = globals.bind(handle, 4..=4, ())?;
        let request = manager.create_params(handle, ());
        request.add(fd.as_fd(), 0, 0, stride as u32, 0, 0);
        let buffer = request.create_immed(
            width as i32,
            height as i32,
            XR24,
            params::Flags::empty(),
            handle,
            (),
        );

        return Ok(Held {
            size,
            number,
            file: memory,
            buffer,
        });
    }

    let file = if mode == "screencopy-sealed" {
        OutputMemory::wayland_pool(len)?.1
    } else {
        crate::harness::shm_file(len)?
    };

    let format = if mode == "screencopy-hdr" {
        wl_shm::Format::Xrgb2101010
    } else {
        wl_shm::Format::Xrgb8888
    };
    let buffer = crate::harness::file_buffer(globals, handle, &file, width, height, format)?;

    Ok(Held {
        size,
        number,
        file,
        buffer,
    })
}

/// Write the captured XRGB8888 buffer as raw RGB, replacing `out` atomically.
fn write_rgb(file: &File, size: (u32, u32), out: &str, hdr: bool) -> std::io::Result<()> {
    let mut pixels = vec![0; size.0 as usize * size.1 as usize * 4];
    file.read_exact_at(&mut pixels, 0)?;

    let rgb: Vec<u8> = if hdr {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| {
                let word = u32::from_le_bytes(*pixel);

                [20, 10, 0].map(|shift| ((word >> shift) & 1023) as u16)
            })
            .flat_map(u16::to_le_bytes)
            .collect()
    } else {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[2], pixel[1], pixel[0]])
            .collect()
    };
    let temporary = format!("{out}.tmp");
    std::fs::write(&temporary, rgb)?;

    std::fs::rename(temporary, out)
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Screencopy {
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

delegate_noop!(Screencopy: ignore wl_output::WlOutput);
delegate_noop!(Screencopy: ignore wl_shm::WlShm);
delegate_noop!(Screencopy: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Screencopy: ignore wl_buffer::WlBuffer);
delegate_noop!(Screencopy: ignore dmabuf::ZwpLinuxDmabufV1);
delegate_noop!(Screencopy: ignore params::ZwpLinuxBufferParamsV1);
delegate_noop!(Screencopy: ignore manager::ZwlrScreencopyManagerV1);

impl Dispatch<frame::ZwlrScreencopyFrameV1, ()> for Screencopy {
    fn event(
        state: &mut Self,
        _: &frame::ZwlrScreencopyFrameV1,
        event: frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            frame::Event::Buffer {
                format,
                width,
                height,
                stride,
            } => {
                if format == wayland_client::WEnum::Value(wl_shm::Format::Xrgb2101010) {
                    state.hdr = true;
                } else {
                    state.shm = Some((width, height, stride));
                }
            }
            frame::Event::LinuxDmabuf {
                format,
                width,
                height,
            } => {
                assert_eq!(format, XR24, "unexpected dma-buf format");
                state.dmabuf = Some((format, width, height));
            }
            frame::Event::BufferDone => state.buffer_done = true,
            frame::Event::Damage {
                x,
                y,
                width,
                height,
            } => state.damage.push((x, y, width, height)),
            frame::Event::Ready { .. } => state.outcome = Some(Outcome::Ready),
            frame::Event::Failed => state.outcome = Some(Outcome::Failed),
            _ => {}
        }
    }
}
