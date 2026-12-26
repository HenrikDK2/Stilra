//! `policy-wlr`: wlr-screencopy output copies.
use super::*;
use std::io::BufRead;
use stilra_wlclient::{ignore_registry, noop_core};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1 as frame, zwlr_screencopy_manager_v1 as manager,
};

#[derive(Default)]
struct Wlr {
    /// Size of the shm buffer the frame announced.
    size: Option<(u32, u32)>,
    done: bool,
    outcome: Option<bool>,
}

pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let (_, globals, mut queue) = crate::harness::connect::<Wlr>()?;
    let handle = &queue.handle();
    let output: wl_output::WlOutput = globals.bind(handle, 1..=4, ())?;
    let manager: manager::ZwlrScreencopyManagerV1 = globals.bind(handle, 3..=3, ())?;

    for command in std::io::stdin().lock().lines() {
        match command?.as_str() {
            "c" => {
                let mut state = Wlr::default();
                let frame = manager.capture_output(0, &output, handle, ());
                progress::until(&mut queue, &mut state, "screencopy constraints", |state| {
                    Ok(state.done || state.outcome.is_some())
                })?;

                if let Some((width, height)) = state.request()? {
                    let buffer = shm_buffer(&globals, handle, width, height)?;
                    frame.copy(&buffer);
                    queue.roundtrip(&mut state)?;
                    eprintln!("wlr requested");
                    progress::until(&mut queue, &mut state, "screencopy result", |state| {
                        Ok(state.outcome.is_some())
                    })?;
                    buffer.destroy();
                }

                let outcome = if state.outcome == Some(true) {
                    "ready"
                } else {
                    "failed"
                };
                eprintln!("wlr {outcome}");
                frame.destroy();
                queue.flush()?;
            }
            "x" => break,
            other => return Err(format!("unknown command {other}").into()),
        }
    }

    Ok(())
}

noop_core!(
    Wlr: wl_output::WlOutput, wl_shm::WlShm, wl_shm_pool::WlShmPool, wl_buffer::WlBuffer,
    manager::ZwlrScreencopyManagerV1
);

ignore_registry!(Wlr);

impl Dispatch<frame::ZwlrScreencopyFrameV1, ()> for Wlr {
    fn event(
        state: &mut Self,
        _: &frame::ZwlrScreencopyFrameV1,
        event: frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.update(event);
    }
}

impl Wlr {
    fn request(&self) -> Result<Option<(u32, u32)>, &'static str> {
        match (self.outcome, self.done, self.size) {
            (Some(false), _, _) => Ok(None),
            (Some(true), _, _) => Err("ready before copy"),
            (_, false, _) => Err("constraints not complete"),
            (_, true, None) => Err("no supported screencopy SHM layout"),
            (_, true, size) => Ok(size),
        }
    }

    fn update(&mut self, event: frame::Event) {
        match event {
            frame::Event::Buffer {
                format: wayland_client::WEnum::Value(wl_shm::Format::Xrgb8888),
                width,
                height,
                stride,
            } if width.checked_mul(4) == Some(stride)
                && harness::image_bytes(width as i32, height as i32).is_ok() =>
            {
                self.size = Some((width, height))
            }
            frame::Event::BufferDone => self.done = true,
            frame::Event::Ready { .. } => self.outcome = Some(true),
            frame::Event::Failed => self.outcome = Some(false),
            _ => {}
        }
    }
}

#[test]
fn constraints_can_arrive_late_or_without_a_usable_layout() {
    let mut state = Wlr::default();
    let buffer = |stride| frame::Event::Buffer {
        format: wayland_client::WEnum::Value(wl_shm::Format::Xrgb8888),
        width: 40,
        height: 15,
        stride,
    };
    assert!(!state.done);
    state.update(buffer(160));
    assert!(!state.done);
    state.update(frame::Event::BufferDone);
    assert_eq!(state.request(), Ok(Some((40, 15))));
    state.update(frame::Event::Failed);
    assert_eq!(state.request(), Ok(None));

    let mut state = Wlr::default();
    state.update(buffer(159));
    state.update(frame::Event::BufferDone);
    assert!(state.request().is_err());
}
