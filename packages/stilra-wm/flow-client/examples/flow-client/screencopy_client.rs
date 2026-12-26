//! Output capture client over wlr-screencopy for the screencopy flows.
//!
//! `screencopy-shm|screencopy-sealed|screencopy-dmabuf|screencopy-small OUT` binds the
//! manager, learns the output size from a probe frame, prints `capture ready <w> <h>`, then
//! reads stdin lines:
//! `c` copies the output, `f` copies it with damage, `r X Y W H` copies a region with
//! damage; each prints `captured <seq> rects=<x,y,w,h;...>` and writes the buffer as raw RGB
//! to `OUT` (skipped for `-`); `s N` picks buffer number N (default 0) for later copies; `x`
//! exits. Each number keeps its current size, so damage is per buffer. `screencopy-small`
//! always attaches a 16x16 buffer. `screencopy-hdr` attaches XRGB2101010 buffers, prints
//! `hdr offered <true|false>` after `capture ready`, and writes each pixel as three
//! little-endian 16-bit codes (red, green, blue; 10 bits used).
use super::*;
use std::{fs::File, io::BufRead};
use stilra_test::{CaptureDump, DumpFormat};
use stilra_wlclient::{ignore_registry, noop_core};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_v1 as dmabuf,
};

use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1 as frame, zwlr_screencopy_manager_v1 as manager,
};

use stilra_sys::memory::OutputMemory;
use stilra_sys_dmabuf::dmabuf::Udmabuf;

mod request;
use request::Request;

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
    shm: Option<Layout>,
    dmabuf: Option<(u32, u32, u32)>,
    buffer_done: bool,
    /// The frame announced an XRGB2101010 buffer.
    hdr: Option<Layout>,
    damage: Vec<(u32, u32, u32, u32)>,
    outcome: Option<Outcome>,
}

#[derive(Clone, Copy)]
struct Layout {
    width: u32,
    height: u32,
    stride: u32,
}

/// A buffer and the memory behind it.
struct Held {
    size: (u32, u32),
    file: File,
    buffer: wl_buffer::WlBuffer,
}

pub fn run(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(2).ok_or("missing output path")?;
    let (_, globals, mut queue) = harness::connect::<Screencopy>()?;
    let handle = &queue.handle();
    let shm = globals.bind(handle, 1..=1, ())?;
    let output = harness::capture_output(&globals, handle)?;
    let manager: manager::ZwlrScreencopyManagerV1 = globals.bind(handle, 3..=3, ())?;
    let mut state = Screencopy::default();

    let probe = manager.capture_output(0, &output, handle, ());
    announce(&mut queue, &mut state)?;
    probe.destroy();

    let (width, height) = state.dimensions(mode, true)?;
    assert!(
        mode != "screencopy-dmabuf" || state.dmabuf.is_some(),
        "linux_dmabuf event missing"
    );
    eprintln!("capture ready {width} {height}");

    if mode == "screencopy-hdr" {
        eprintln!("hdr offered {}", state.hdr.is_some());
    }

    let mut held = std::collections::BTreeMap::<usize, Held>::new();
    let mut seq = 0;
    let mut number = 0;

    for command in std::io::stdin().lock().lines() {
        let request = Request::parse(&command?)?;
        let frame = match request {
            Request::Exit => break,
            Request::Select(slot) => {
                number = slot;
                continue;
            }
            Request::Copy | Request::Damage => manager.capture_output(0, &output, handle, ()),
            Request::Region(x, y, w, h) => {
                manager.capture_output_region(0, &output, x, y, w, h, handle, ())
            }
        };

        announce(&mut queue, &mut state)?;

        // A frame that cannot be captured fails before it describes any buffer.
        if state.outcome == Some(Outcome::Failed) {
            frame.destroy();
            eprintln!("capture requested");
            eprintln!("capture failed");
            continue;
        }

        let size = state.dimensions(mode, false)?;
        let slot = Held::select(&mut held, number, size, || {
            allocate(mode, &globals, &shm, handle, size)
        })?;
        let buffer = &slot.buffer;
        if request == Request::Copy {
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
            let encoding = if mode == "screencopy-hdr" {
                DumpFormat::Rgb10Le
            } else {
                DumpFormat::Rgb8
            };
            let length = CaptureDump::pixel_bytes(size.0, size.1)?;
            CaptureDump::new(&slot.file, length).write(&out, encoding)?;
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
    state.hdr = None;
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
    shm: &wl_shm::WlShm,
    handle: &QueueHandle<Screencopy>,
    size: (u32, u32),
) -> Result<Held, Box<dyn std::error::Error>> {
    let (width, height) = size;
    let len = CaptureDump::pixel_bytes(width, height)?;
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

        request.destroy();
        manager.destroy();
        return Ok(Held {
            size,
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

    let buffer = crate::harness::packed_buffer(shm, handle, &file, width, height, format)?;

    Ok(Held { size, file, buffer })
}

ignore_registry!(Screencopy);

noop_core!(
    Screencopy: wl_output::WlOutput, wl_shm::WlShm, wl_shm_pool::WlShmPool, wl_buffer::WlBuffer,
    dmabuf::ZwpLinuxDmabufV1, params::ZwpLinuxBufferParamsV1, manager::ZwlrScreencopyManagerV1
);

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
                    state.hdr = Some(Layout {
                        width,
                        height,
                        stride,
                    });
                } else if format == wayland_client::WEnum::Value(wl_shm::Format::Xrgb8888) {
                    state.shm = Some(Layout {
                        width,
                        height,
                        stride,
                    });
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

impl Drop for Held {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}
