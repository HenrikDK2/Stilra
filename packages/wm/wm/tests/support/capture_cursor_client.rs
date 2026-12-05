//! Cursor session client over ext-image-copy-capture for the capture flows.
//!
//! `cursor-session OUT [APP_ID]` opens a pointer cursor session on the output
//! (or the toplevel with `APP_ID`) and its capture session, prints
//! `cursor ready <w> <h>`, and logs every cursor event (`cursor enter`,
//! `cursor leave`, `cursor hotspot <x> <y>`, `cursor position <x> <y>`) while
//! dispatching. Stdin lines: `w <x> <y>` dispatches until the reported position
//! is (`x`, `y`); `l` dispatches until the cursor left; `f` captures one
//! ARGB8888 frame, prints `captured <seq> rects=<x,y,w,h;...>` and writes the
//! raw BGRA buffer to `OUT`; `x` exits.
use super::*;
use std::{fs::File, io::BufRead, os::unix::fs::FileExt};
use wayland_protocols::ext::image_capture_source::v1::client::{
    ext_image_capture_source_v1 as source, ext_output_image_capture_source_manager_v1 as sources,
};

use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_cursor_session_v1 as cursor_session,
    ext_image_copy_capture_frame_v1 as frame, ext_image_copy_capture_manager_v1 as manager,
    ext_image_copy_capture_session_v1 as session,
};

use crate::capture_window as window;

#[derive(Default)]
struct Cursor {
    toplevels: window::Toplevels,
    size: Option<(u32, u32)>,
    shm_argb: bool,
    constraints_done: bool,
    position: Option<(i32, i32)>,
    damage: Vec<(i32, i32, i32, i32)>,
    /// `Some(true)` after `ready`, `Some(false)` after `failed`.
    outcome: Option<bool>,
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(2).ok_or("missing output path")?;
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Cursor>(&conn)?;
    let handle = &queue.handle();
    let output: wl_output::WlOutput = globals.bind(handle, 1..=4, ())?;
    let seat: wl_seat::WlSeat = globals.bind(handle, 1..=5, ())?;
    let pointer = seat.get_pointer(handle, ());
    let sources: sources::ExtOutputImageCaptureSourceManagerV1 = globals.bind(handle, 1..=1, ())?;
    let manager: manager::ExtImageCopyCaptureManagerV1 = globals.bind(handle, 1..=1, ())?;
    let mut state = Cursor::default();

    let source = if std::env::args().nth(3).is_some() {
        window::source(&globals, &mut queue, &mut state)?
    } else {
        sources.create_source(&output, handle, ())
    };

    let cursor = manager.create_pointer_cursor_session(&source, &pointer, handle, ());
    let session = cursor.get_capture_session(handle, ());

    while !state.constraints_done {
        queue.blocking_dispatch(&mut state)?;
    }

    let (width, height) = state.size.ok_or("no buffer size")?;
    assert!(state.shm_argb, "ARGB8888 shm not advertised");
    let stride = width as i32 * 4;
    let len = width as usize * height as usize * 4;
    let file = stilra_sys::memory::anonymous_file()?;
    file.set_len(len as u64)?;
    let shm: wl_shm::WlShm = globals.bind(handle, 1..=1, ())?;
    let pool = shm.create_pool(file.as_fd(), len as i32, handle, ());
    let buffer = pool.create_buffer(
        0,
        width as i32,
        height as i32,
        stride,
        wl_shm::Format::Argb8888,
        handle,
        (),
    );
    pool.destroy();
    eprintln!("cursor ready {width} {height}");
    let mut seq = 0;

    for command in std::io::stdin().lock().lines() {
        let command = command?;
        let words: Vec<&str> = command.split_whitespace().collect();

        match words.as_slice() {
            ["w", x, y] => {
                let wanted = Some((x.parse()?, y.parse()?));

                while state.position != wanted {
                    queue.blocking_dispatch(&mut state)?;
                }

                continue;
            }
            ["l"] => {
                while state.position.is_some() {
                    queue.blocking_dispatch(&mut state)?;
                }

                continue;
            }
            ["f"] => {}
            ["x"] => break,
            _ => return Err(format!("unknown command {command}").into()),
        }

        let frame = session.create_frame(handle, ());
        frame.attach_buffer(&buffer);
        // Deliberately larger than the buffer: the compositor clips client damage.
        frame.damage_buffer(0, 0, 4096, 4096);
        frame.capture();
        state.outcome = None;
        state.damage.clear();

        while state.outcome.is_none() {
            queue.blocking_dispatch(&mut state)?;
        }

        frame.destroy();

        if state.outcome == Some(false) {
            eprintln!("capture failed");
            continue;
        }

        seq += 1;
        write_raw(&file, len, &out)?;

        let rects: Vec<String> = state
            .damage
            .iter()
            .map(|(x, y, w, h)| format!("{x},{y},{w},{h}"))
            .collect();
        eprintln!("captured {seq} rects={}", rects.join(";"));
    }

    session.destroy();
    cursor.destroy();
    source.destroy();
    queue.roundtrip(&mut state)?;

    Ok(())
}

/// Write the captured buffer bytes unchanged, replacing `out` atomically.
fn write_raw(file: &File, len: usize, out: &str) -> std::io::Result<()> {
    let mut pixels = vec![0; len];
    file.read_exact_at(&mut pixels, 0)?;
    let temporary = format!("{out}.tmp");
    std::fs::write(&temporary, pixels)?;

    std::fs::rename(temporary, out)
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Cursor {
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

delegate_noop!(Cursor: ignore wl_output::WlOutput);
delegate_noop!(Cursor: ignore wl_seat::WlSeat);
delegate_noop!(Cursor: ignore wl_pointer::WlPointer);
delegate_noop!(Cursor: ignore wl_shm::WlShm);
delegate_noop!(Cursor: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Cursor: ignore wl_buffer::WlBuffer);
delegate_noop!(Cursor: ignore source::ExtImageCaptureSourceV1);
delegate_noop!(Cursor: ignore sources::ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(Cursor: ignore manager::ExtImageCopyCaptureManagerV1);
window::listing!(Cursor);

impl window::Listing for Cursor {
    fn toplevels(&mut self) -> &mut window::Toplevels {
        &mut self.toplevels
    }
}

impl Dispatch<cursor_session::ExtImageCopyCaptureCursorSessionV1, ()> for Cursor {
    fn event(
        state: &mut Self,
        _: &cursor_session::ExtImageCopyCaptureCursorSessionV1,
        event: cursor_session::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            cursor_session::Event::Enter => eprintln!("cursor enter"),
            cursor_session::Event::Leave => {
                state.position = None;
                eprintln!("cursor leave");
            }
            cursor_session::Event::Hotspot { x, y } => eprintln!("cursor hotspot {x} {y}"),
            cursor_session::Event::Position { x, y } => {
                state.position = Some((x, y));
                eprintln!("cursor position {x} {y}");
            }
            _ => {}
        }
    }
}

impl Dispatch<session::ExtImageCopyCaptureSessionV1, ()> for Cursor {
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
                state.shm_argb |= format == wayland_client::WEnum::Value(wl_shm::Format::Argb8888);
            }
            session::Event::Done => state.constraints_done = true,
            session::Event::Stopped => panic!("cursor capture session stopped"),
            _ => {}
        }
    }
}

impl Dispatch<frame::ExtImageCopyCaptureFrameV1, ()> for Cursor {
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
            frame::Event::Ready => state.outcome = Some(true),
            frame::Event::Failed { .. } => state.outcome = Some(false),
            _ => {}
        }
    }
}
