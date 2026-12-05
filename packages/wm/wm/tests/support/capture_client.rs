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
use std::{fs::File, io::BufRead, os::unix::fs::FileExt};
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

use stilra_sys::{dmabuf::Udmabuf, memory::OutputMemory};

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

#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "probe records independent protocol state flags"
)]
struct Capture {
    size: Option<(u32, u32)>,
    shm_xrgb: bool,
    dmabuf_xr24: bool,
    constraints_done: bool,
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
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Capture>(&conn)?;
    let handle = &queue.handle();
    let output: wl_output::WlOutput = globals.bind(handle, 1..=4, ())?;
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

    while !state.constraints_done {
        queue.blocking_dispatch(&mut state)?;
    }

    let (width, height) = state.size.ok_or("no buffer size")?;

    if state.stopped {
        eprintln!("capture stopped");
        return Ok(());
    }

    assert!(state.shm_xrgb, "XRGB8888 shm not advertised");
    assert!(state.dmabuf_xr24, "XR24 dma-buf not advertised");
    let len = width as usize * height as usize * 4;

    // `capture-small` attaches a buffer below the advertised size.
    let (file, buffer) = if mode == "capture-small" {
        allocate(mode, &globals, handle, 16, 16, 16 * 16 * 4)?
    } else {
        allocate(mode, &globals, handle, width, height, len)?
    };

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

        let frame = session.create_frame(handle, ());
        frame.attach_buffer(&buffer);

        // A buffer's first capture must be fully damaged by the client.
        // Window clients hint the largest damage, beyond any window or output.
        if seq == 0 && window {
            frame.damage_buffer(0, 0, i32::MAX, i32::MAX);
        } else if seq == 0 {
            frame.damage_buffer(0, 0, width as i32, height as i32);
        }

        frame.capture();
        state.outcome = Some(Outcome::Pending);
        state.damage.clear();

        // The compositor has seen the request once the roundtrip returns.
        queue.roundtrip(&mut state)?;
        eprintln!("capture requested");

        while matches!(state.outcome, Some(Outcome::Pending)) {
            queue.blocking_dispatch(&mut state)?;
        }

        frame.destroy();

        if let Some(Outcome::Failed(reason)) = state.outcome {
            eprintln!("capture failed {reason}");
            continue;
        }

        seq += 1;

        // The benchmark passes `-`: it measures delivery, not the client's readback.
        if out != "-" {
            write_rgb(&file, len, &out)?;
        }

        let rects: Vec<String> = state
            .damage
            .iter()
            .map(|(x, y, w, h)| format!("{x},{y},{w},{h}"))
            .collect();
        eprintln!("captured {seq} rects={}", rects.join(";"));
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
    handle: &QueueHandle<Capture>,
    width: u32,
    height: u32,
    len: usize,
) -> Result<(File, wl_buffer::WlBuffer), Box<dyn std::error::Error>> {
    let stride = width as i32 * 4;

    if mode.starts_with("capture-dmabuf") {
        // udmabuf takes whole pages; window sizes need not fill the last one.
        let pages = len.next_multiple_of(PAGE_SIZE);
        let (_, memory) = OutputMemory::wayland_pool(pages)?;
        let fd = Udmabuf::open()?.create(memory.as_fd(), 0, pages as u64)?;

        // A held write fence from the flow (on stdout) keeps the buffer busy.
        if mode == "capture-dmabuf-fence" {
            let fence = std::io::stdout();
            stilra_sys::dmabuf::import_sync_file(
                fd.as_fd(),
                stilra_sys::dmabuf::Access::Write,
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
        return Ok((memory, buffer));
    }

    let file = if matches!(mode, "capture-sealed" | "capture-cursor") {
        OutputMemory::wayland_pool(len)?.1
    } else {
        let file = stilra_sys::memory::anonymous_file()?;
        file.set_len(len as u64)?;
        file
    };

    let shm: wl_shm::WlShm = globals.bind(handle, 1..=1, ())?;
    let pool = shm.create_pool(file.as_fd(), len as i32, handle, ());
    let buffer = pool.create_buffer(
        0,
        width as i32,
        height as i32,
        stride,
        wl_shm::Format::Xrgb8888,
        handle,
        (),
    );
    pool.destroy();

    Ok((file, buffer))
}

/// Write the captured XRGB8888 buffer as raw RGB, replacing `out` atomically.
fn write_rgb(file: &File, len: usize, out: &str) -> std::io::Result<()> {
    let mut pixels = vec![0; len];
    file.read_exact_at(&mut pixels, 0)?;
    let rgb: Vec<u8> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [pixel[2], pixel[1], pixel[0]])
        .collect();
    let temporary = format!("{out}.tmp");
    std::fs::write(&temporary, rgb)?;

    std::fs::rename(temporary, out)
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Capture {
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

delegate_noop!(Capture: ignore wl_output::WlOutput);
delegate_noop!(Capture: ignore wl_shm::WlShm);
delegate_noop!(Capture: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Capture: ignore wl_buffer::WlBuffer);
delegate_noop!(Capture: ignore dmabuf::ZwpLinuxDmabufV1);
delegate_noop!(Capture: ignore params::ZwpLinuxBufferParamsV1);
delegate_noop!(Capture: ignore source::ExtImageCaptureSourceV1);
window::listing!(Capture);

impl window::Listing for Capture {
    fn toplevels(&mut self) -> &mut window::Toplevels {
        &mut self.toplevels
    }
}
delegate_noop!(Capture: ignore sources::ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(Capture: ignore manager::ExtImageCopyCaptureManagerV1);

impl Dispatch<session::ExtImageCopyCaptureSessionV1, ()> for Capture {
    fn event(
        state: &mut Self,
        _: &session::ExtImageCopyCaptureSessionV1,
        event: session::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            session::Event::BufferSize { width, height } => state.size = Some((width, height)),
            session::Event::ShmFormat { format } => {
                state.shm_xrgb |= format == wayland_client::WEnum::Value(wl_shm::Format::Xrgb8888);
            }
            session::Event::DmabufFormat { format, modifiers } => {
                let linear = modifiers
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .any(|modifier| u64::from_ne_bytes(*modifier) == 0);
                state.dmabuf_xr24 |= format == XR24 && linear;
            }
            session::Event::Done => state.constraints_done = true,
            session::Event::Stopped => {
                state.stopped = true;
                state.constraints_done = true;
            }
            _ => {}
        }
    }
}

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
