//! Confirm a single output copy before exercising the stop-sharing key.
use super::{MAX_DIMENSION, Result, private_connection};
use std::{
    io::{self, Write},
    os::fd::AsFd,
};
use stilra_sys::{event::Poll, memory::OutputMemory};
use stilra_wlclient::{ignore_registry, noop_core};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    globals::registry_queue_init,
    protocol::{wl_buffer::WlBuffer, wl_output::WlOutput, wl_shm, wl_shm_pool::WlShmPool},
};
use wayland_protocols::ext::image_capture_source::v1::client::{
    ext_image_capture_source_v1::ExtImageCaptureSourceV1,
    ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
};
use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_frame_v1 as frame,
    ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
    ext_image_copy_capture_session_v1 as session,
};

#[derive(Default)]
struct Capture {
    size: Option<(u32, u32)>,
    xrgb: bool,
    done: bool,
    stopped: bool,
    ready: Option<bool>,
}

impl Capture {
    fn layout(&self) -> Result<(i32, i32)> {
        let (width, height) = self.size.ok_or("no output size")?;
        let limit = 1..=MAX_DIMENSION as u32;

        if !self.done
            || !self.xrgb
            || self.stopped
            || !limit.contains(&width)
            || !limit.contains(&height)
        {
            return Err("unavailable XRGB output or invalid capture dimensions".into());
        }

        Ok((width as i32, height as i32))
    }

    fn confirm(&self, mut out: impl Write) -> Result<()> {
        if self.ready != Some(true) || self.stopped {
            return Err("output capture stopped or failed".into());
        }

        writeln!(out, "captured")?;
        out.flush()?;
        Ok(())
    }
}

ignore_registry!(Capture);
noop_core!(
    Capture: WlOutput, ExtImageCaptureSourceV1, ExtOutputImageCaptureSourceManagerV1,
    ExtImageCopyCaptureManagerV1, wl_shm::WlShm, WlShmPool, WlBuffer
);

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
            session::Event::ShmFormat {
                format: WEnum::Value(wl_shm::Format::Xrgb8888),
            } => state.xrgb = true,
            session::Event::Done => state.done = true,
            session::Event::Stopped => state.stopped = true,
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
            frame::Event::Ready => state.ready = Some(true),
            frame::Event::Failed { .. } => state.ready = Some(false),
            _ => {}
        }
    }
}

pub(super) fn run() -> Result<()> {
    let conn = private_connection()?;
    let (globals, mut queue) = registry_queue_init::<Capture>(&conn)?;
    let handle = queue.handle();
    let output: WlOutput = globals.bind(&handle, 1..=1, ())?;
    let shm: wl_shm::WlShm = globals.bind(&handle, 1..=1, ())?;
    let sources: ExtOutputImageCaptureSourceManagerV1 = globals.bind(&handle, 1..=1, ())?;
    let manager: ExtImageCopyCaptureManagerV1 = globals.bind(&handle, 1..=1, ())?;
    let source = sources.create_source(&output, &handle, ());
    let session = manager.create_session(&source, Options::empty(), &handle, ());
    source.destroy();

    let mut capture = Capture::default();

    while !capture.done && !capture.stopped {
        queue.blocking_dispatch(&mut capture)?;
    }

    let (width, height) = capture.layout()?;
    let length = width * height * 4;
    let (_memory, file) = OutputMemory::wayland_pool(length as usize)?;
    let pool = shm.create_pool(file.as_fd(), length, &handle, ());
    let buffer = pool.create_buffer(
        0,
        width,
        height,
        width * 4,
        wl_shm::Format::Xrgb8888,
        &handle,
        (),
    );
    pool.destroy();

    let frame = session.create_frame(&handle, ());
    frame.attach_buffer(&buffer);
    frame.damage_buffer(0, 0, width, height);
    frame.capture();

    while capture.ready.is_none() && !capture.stopped {
        queue.blocking_dispatch(&mut capture)?;
    }

    frame.destroy();
    buffer.destroy();
    queue.flush()?;

    // Keep serving the session until the compositor stops it or the driver
    // closes stdin. The driver owns the timeout for the initial copy.
    let events = Poll::new()?;
    events.watch(io::stdin().as_fd(), 0)?;
    events.watch(conn.as_fd(), 1)?;
    capture.confirm(io::stdout().lock())?;

    while !capture.stopped && events.wait()? == 1 {
        queue.blocking_dispatch(&mut capture)?;
    }

    session.destroy();
    queue.flush()?;
    Ok(())
}

#[test]
fn only_live_confirmed_copies_emit_the_marker() {
    let mut capture = Capture {
        done: true,
        size: Some((640, 480)),
        ..Default::default()
    };
    assert!(capture.layout().is_err());
    capture.xrgb = true;
    assert_eq!(capture.layout().unwrap(), (640, 480));
    capture.size = Some((u32::MAX, 1));
    assert!(capture.layout().is_err());

    let mut out = Vec::new();
    assert!(capture.confirm(&mut out).is_err());
    capture.ready = Some(false);
    assert!(capture.confirm(&mut out).is_err());
    capture.stopped = true;
    capture.ready = Some(true);
    assert!(capture.confirm(&mut out).is_err());
    assert!(out.is_empty());

    capture.stopped = false;
    capture.confirm(&mut out).unwrap();
    assert_eq!(out, b"captured\n");
}
