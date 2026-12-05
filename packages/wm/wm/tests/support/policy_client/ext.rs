//! `policy-ext`: several ext-image-copy-capture sessions on one connection.
use super::*;
use std::io::BufRead;
use wayland_protocols::ext::image_capture_source::v1::client::{
    ext_image_capture_source_v1 as source, ext_output_image_capture_source_manager_v1 as sources,
};

use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_cursor_session_v1 as cursor_session,
    ext_image_copy_capture_frame_v1 as frame, ext_image_copy_capture_manager_v1 as manager,
    ext_image_copy_capture_session_v1 as session,
};

#[derive(Default)]
struct Ext {
    /// Buffer size of each session by number; absent until constraints arrive.
    sizes: Vec<Option<(u32, u32)>>,
    /// The frame outcome not yet consumed: `true` is ready.
    outcome: Option<bool>,
}

pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let (_, globals, mut queue) = crate::harness::connect::<Ext>()?;
    let handle = &queue.handle();
    let output = crate::harness::capture_output(&globals, handle)?;
    let sources: sources::ExtOutputImageCaptureSourceManagerV1 = globals.bind(handle, 1..=1, ())?;
    let manager: manager::ExtImageCopyCaptureManagerV1 = globals.bind(handle, 1..=1, ())?;
    let source = sources.create_source(&output, handle, ());
    let mut state = Ext::default();
    let mut sessions = Vec::new();
    let mut cursors = Vec::new();

    for command in std::io::stdin().lock().lines() {
        let command = command?;
        let words: Vec<&str> = command.split_whitespace().collect();

        match words.as_slice() {
            ["s"] => {
                let number = sessions.len();
                state.sizes.push(None);
                sessions.push(manager.create_session(
                    &source,
                    manager::Options::empty(),
                    handle,
                    number,
                ));
                queue.roundtrip(&mut state)?;
            }
            ["f", number] => {
                let number: usize = number.parse()?;
                let (width, height) = state.sizes[number].ok_or("session has no constraints")?;
                let buffer = shm_buffer(&globals, handle, width, height)?;
                let frame = sessions[number].create_frame(handle, number);
                frame.attach_buffer(&buffer);
                frame.damage_buffer(0, 0, width as i32, height as i32);
                frame.capture();
                state.outcome = None;
                queue.roundtrip(&mut state)?;
                eprintln!("frame {number} requested");

                while state.outcome.is_none() {
                    queue.blocking_dispatch(&mut state)?;
                }

                frame.destroy();
            }
            ["c"] => {
                let seat: wl_seat::WlSeat = globals.bind(handle, 1..=5, ())?;
                let pointer = seat.get_pointer(handle, ());
                cursors.push(manager.create_pointer_cursor_session(&source, &pointer, handle, ()));
                queue.roundtrip(&mut state)?;
            }
            ["d", number] => {
                let number: usize = number.parse()?;
                sessions[number].destroy();
                queue.roundtrip(&mut state)?;
                eprintln!("session {number} destroyed");
            }
            ["p"] => {
                queue.roundtrip(&mut state)?;
                eprintln!("synced");
            }
            ["x"] => break,
            _ => return Err(format!("unknown command {command}").into()),
        }
    }

    Ok(())
}

delegate_noop!(Ext: ignore wl_output::WlOutput);
delegate_noop!(Ext: ignore wl_shm::WlShm);
delegate_noop!(Ext: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Ext: ignore wl_buffer::WlBuffer);
delegate_noop!(Ext: ignore source::ExtImageCaptureSourceV1);
delegate_noop!(Ext: ignore sources::ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(Ext: ignore manager::ExtImageCopyCaptureManagerV1);
delegate_noop!(Ext: ignore wl_seat::WlSeat);
delegate_noop!(Ext: ignore wl_pointer::WlPointer);

impl Dispatch<cursor_session::ExtImageCopyCaptureCursorSessionV1, ()> for Ext {
    fn event(
        _: &mut Self,
        _: &cursor_session::ExtImageCopyCaptureCursorSessionV1,
        event: cursor_session::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            cursor_session::Event::Enter => eprintln!("cursor enter"),
            cursor_session::Event::Leave => eprintln!("cursor leave"),
            _ => {}
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Ext {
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

impl Dispatch<session::ExtImageCopyCaptureSessionV1, usize> for Ext {
    fn event(
        state: &mut Self,
        _: &session::ExtImageCopyCaptureSessionV1,
        event: session::Event,
        number: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            session::Event::BufferSize { width, height } => {
                state.sizes[*number] = Some((width, height));
            }
            session::Event::Done => eprintln!("session {number} ready"),
            session::Event::Stopped => eprintln!("session {number} stopped"),
            _ => {}
        }
    }
}

impl Dispatch<frame::ExtImageCopyCaptureFrameV1, usize> for Ext {
    fn event(
        state: &mut Self,
        _: &frame::ExtImageCopyCaptureFrameV1,
        event: frame::Event,
        number: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            frame::Event::Ready => {
                eprintln!("frame {number} ready");
                state.outcome = Some(true);
            }
            frame::Event::Failed { .. } => {
                eprintln!("frame {number} failed");
                state.outcome = Some(false);
            }
            _ => {}
        }
    }
}
