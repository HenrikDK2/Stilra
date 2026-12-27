//! Output capture client over ext-image-copy-capture for the capture flows.
//!
//! Modes `capture-shm`, `capture-cursor` (sealed, cursor embedded), `capture-sealed`,
//! `capture-small`, `capture-truncate` (shm; stdin `t` truncates the pool to
//! zero and prints `truncated`), `capture-dmabuf` and `capture-dmabuf-fence`, each with an
//! `OUT` path, open an output session; `capture-window[-cursor|-sealed|-dmabuf] OUT APP_ID`
//! opens a toplevel session. Prints `capture ready <w> <h>`, then reads stdin
//! lines: `f` captures one frame, prints `captured <seq> rects=<x,y,w,h;...>`
//! and writes the buffer as raw RGB to `OUT` (skipped for `-`); `x` exits.
use super::*;
use std::{fs::File, io::BufRead};
use stilra_test::{CaptureDump, DumpFormat};
use stilra_wlclient::{ignore_registry, noop_core};
use wayland_protocols::ext::image_capture_source::v1::client::{
    ext_image_capture_source_v1 as source, ext_output_image_capture_source_manager_v1 as sources,
};

use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_frame_v1 as frame, ext_image_copy_capture_manager_v1 as manager,
    ext_image_copy_capture_session_v1 as session,
};

use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_v1 as dmabuf,
};

use stilra_sys::memory::OutputMemory;
use stilra_sys_dmabuf::dmabuf::Udmabuf;

use crate::capture_window as window;

/// udmabuf granularity.
const PAGE_SIZE: usize = 4096;

const XR24: u32 = u32::from_le_bytes(*b"XR24");

/// What the frame reported before `ready` or `failed`.
enum Outcome {
    Pending,
    Ready,
    Failed(u32),
}

mod constraints;

#[derive(Default)]
struct Capture {
    pending: constraints::Offer,
    current: Option<constraints::Offer>,
    stopped: bool,
    damage: Vec<(i32, i32, i32, i32)>,
    outcome: Option<Outcome>,
    toplevels: window::Toplevels,
}

pub fn run(requested: &str) -> Result<(), Box<dyn std::error::Error>> {
    // `capture-window[-sealed|-dmabuf]` picks a toplevel source; the rest names the buffer.
    let window = requested.starts_with("capture-window");
    let buffer_mode = requested.replacen("capture-window", "capture", 1);
    let mode = buffer_mode.as_str();
    let out = std::env::args().nth(2).ok_or("missing output path")?;
    let (_, globals, mut queue) = harness::connect::<Capture>()?;
    let handle = &queue.handle();
    let shm = globals.bind(handle, 1..=1, ())?;
    let output = harness::capture_output(&globals, handle)?;
    let sources: sources::ExtOutputImageCaptureSourceManagerV1 = globals.bind(handle, 1..=1, ())?;
    let manager: manager::ExtImageCopyCaptureManagerV1 = globals.bind(handle, 1..=1, ())?;
    let mut state = Capture::default();

    let source = if window {
        window::source(&globals, &mut queue, &mut state)?
    } else {
        sources.create_source(&output, handle, ())
    };

    // `capture-cursor` asks for the pointer cursor embedded into the frames.
    let options = if mode == "capture-cursor" {
        manager::Options::PaintCursors
    } else {
        manager::Options::empty()
    };

    let session = manager.create_session(&source, options, handle, ());

    while state.current.is_none() && !state.stopped {
        queue.blocking_dispatch(&mut state)?;
    }

    let Some((mut width, mut height)) = state.size()? else {
        eprintln!("capture stopped");
        session.destroy();
        source.destroy();
        queue.roundtrip(&mut state)?;
        return Ok(());
    };

    let (mut file, mut buffer) = allocate(mode, &globals, &shm, handle, width, height)?;
    let mut fresh = true;
    eprintln!("capture ready {width} {height}");
    let mut seq = 0;

    for command in std::io::stdin().lock().lines() {
        match command?.as_str() {
            "f" => {}

            "t" if mode == "capture-truncate" => {
                file.set_len(0)?;
                eprintln!("truncated");
                continue;
            }
            "x" => break,
            other => return Err(format!("unknown command {other}").into()),
        }

        // stdin can remain idle through several complete constraint batches.
        queue.roundtrip(&mut state)?;
        let Some(size) = state.size()? else {
            eprintln!("capture stopped");
            break;
        };

        if size != (width, height) {
            let replacement = allocate(mode, &globals, &shm, handle, size.0, size.1)?;
            buffer.destroy();
            (file, buffer) = replacement;
            (width, height) = size;
            fresh = true;
        }

        let frame = session.create_frame(handle, ());
        frame.attach_buffer(&buffer);

        // A buffer's first capture must be fully damaged by the client.
        // Window clients hint the largest damage, beyond any window or output.
        if fresh && window {
            frame.damage_buffer(0, 0, i32::MAX, i32::MAX);
        } else if fresh {
            frame.damage_buffer(0, 0, width as i32, height as i32);
        }

        frame.capture();
        state.outcome = Some(Outcome::Pending);
        state.damage.clear();

        // The compositor has seen the request once the roundtrip returns.
        queue.roundtrip(&mut state)?;
        eprintln!("capture requested");

        while matches!(state.outcome, Some(Outcome::Pending)) && !state.stopped {
            queue.blocking_dispatch(&mut state)?;
        }

        frame.destroy();

        if let Some(Outcome::Failed(reason)) = state.outcome {
            eprintln!("capture failed {reason}");
            continue;
        }

        if !matches!(state.outcome, Some(Outcome::Ready)) {
            eprintln!("capture stopped");
            break;
        }

        fresh = false;
        seq += 1;

        // The benchmark passes `-`: it measures delivery, not the client's readback.
        if out != "-" {
            let len = CaptureDump::pixel_bytes(width, height)?;
            CaptureDump::new(&file, len).write(&out, DumpFormat::Rgb8)?;
        }

        state.announce(seq);
    }

    // A window session stops when its toplevel closes.
    // A truncated pool stops the session too.
    assert!(
        !state.stopped || window || mode == "capture-truncate",
        "session stopped"
    );
    session.destroy();
    source.destroy();
    queue.roundtrip(&mut state)?;

    Ok(())
}

/// Create the capture buffer; returns the file to read pixels back from.
fn allocate(
    mode: &str,
    globals: &wayland_client::globals::GlobalList,
    shm: &wl_shm::WlShm,
    handle: &QueueHandle<Capture>,
    width: u32,
    height: u32,
) -> Result<(File, wl_buffer::WlBuffer), Box<dyn std::error::Error>> {
    let (width, height) = if mode == "capture-small" {
        (16, 16)
    } else {
        (width, height)
    };

    let len = harness::image_bytes(width as i32, height as i32)?;
    let stride = width as i32 * 4;

    if mode.starts_with("capture-dmabuf") {
        // udmabuf takes whole pages; window sizes need not fill the last one.
        let pages = len.next_multiple_of(PAGE_SIZE);
        let (_, memory) = OutputMemory::wayland_pool(pages)?;
        let fd = Udmabuf::open()?.create(memory.as_fd(), 0, pages as u64)?;

        // A held write fence from the flow (on stdout) keeps the buffer busy.
        if mode == "capture-dmabuf-fence" {
            let fence = std::io::stdout();
            stilra_sys_dmabuf::dmabuf::import_sync_file(
                fd.as_fd(),
                stilra_sys_dmabuf::dmabuf::Access::Write,
                fence.as_fd(),
            )?;
        }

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
        return Ok((memory, buffer));
    }

    let file = if matches!(mode, "capture-sealed" | "capture-cursor") {
        OutputMemory::wayland_pool(len)?.1
    } else {
        crate::harness::shm_file(len)?
    };

    let format = wl_shm::Format::Xrgb8888;
    let buffer = crate::harness::packed_buffer(shm, handle, &file, width, height, format)?;

    Ok((file, buffer))
}

ignore_registry!(Capture);

noop_core!(
    Capture: wl_output::WlOutput, wl_shm::WlShm, wl_shm_pool::WlShmPool, wl_buffer::WlBuffer,
    dmabuf::ZwpLinuxDmabufV1, params::ZwpLinuxBufferParamsV1, source::ExtImageCaptureSourceV1
);
window::listing!(Capture);

impl window::Listing for Capture {
    fn toplevels(&mut self) -> &mut window::Toplevels {
        &mut self.toplevels
    }
}
noop_core!(
    Capture: sources::ExtOutputImageCaptureSourceManagerV1, manager::ExtImageCopyCaptureManagerV1
);

impl Dispatch<frame::ExtImageCopyCaptureFrameV1, ()> for Capture {
    fn event(
        state: &mut Self,
        _: &frame::ExtImageCopyCaptureFrameV1,
        event: frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            frame::Event::Damage {
                x,
                y,
                width,
                height,
            } => state.damage.push((x, y, width, height)),
            frame::Event::Ready => state.outcome = Some(Outcome::Ready),
            frame::Event::Failed { reason } => {
                let reason = match reason {
                    wayland_client::WEnum::Value(reason) => reason as u32,
                    wayland_client::WEnum::Unknown(reason) => reason,
                };

                state.outcome = Some(Outcome::Failed(reason));
            }
            _ => {}
        }
    }
}

impl Capture {
    fn announce(&self, sequence: u32) {
        let rects: Vec<String> = self
            .damage
            .iter()
            .map(|(x, y, w, h)| format!("{x},{y},{w},{h}"))
            .collect();
        eprintln!("captured {sequence} rects={}", rects.join(";"));
    }
}
