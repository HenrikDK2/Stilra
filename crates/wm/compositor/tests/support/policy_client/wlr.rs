//! `policy-wlr`: wlr-screencopy output copies.
use super::*;
use std::io::BufRead;
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1 as frame, zwlr_screencopy_manager_v1 as manager,
};

#[derive(Default)]
struct Wlr {
    /// Size of the shm buffer the frame announced.
    size: Option<(u32, u32)>,
    outcome: Option<bool>,
}

pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Wlr>(&connection)?;
    let handle = &queue.handle();
    let output: wl_output::WlOutput = globals.bind(handle, 1..=4, ())?;
    let manager: manager::ZwlrScreencopyManagerV1 = globals.bind(handle, 3..=3, ())?;
    let mut state = Wlr::default();

    for command in std::io::stdin().lock().lines() {
        match command?.as_str() {
            "c" => {
                state.size = None;
                state.outcome = None;
                let frame = manager.capture_output(0, &output, handle, ());
                queue.roundtrip(&mut state)?;

                if let Some((width, height)) = state.size {
                    frame.copy(&shm_buffer(&globals, handle, width, height)?);
                    queue.roundtrip(&mut state)?;
                    eprintln!("wlr requested");
                }

                while state.outcome.is_none() {
                    queue.blocking_dispatch(&mut state)?;
                }

                let outcome = if state.outcome == Some(true) {
                    "ready"
                } else {
                    "failed"
                };
                eprintln!("wlr {outcome}");
                frame.destroy();
            }
            "x" => break,
            other => return Err(format!("unknown command {other}").into()),
        }
    }

    Ok(())
}

delegate_noop!(Wlr: ignore wl_output::WlOutput);
delegate_noop!(Wlr: ignore wl_shm::WlShm);
delegate_noop!(Wlr: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Wlr: ignore wl_buffer::WlBuffer);
delegate_noop!(Wlr: ignore manager::ZwlrScreencopyManagerV1);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Wlr {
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

impl Dispatch<frame::ZwlrScreencopyFrameV1, ()> for Wlr {
    fn event(
        state: &mut Self,
        _: &frame::ZwlrScreencopyFrameV1,
        event: frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            frame::Event::Buffer { width, height, .. } => state.size = Some((width, height)),
            frame::Event::Ready { .. } => state.outcome = Some(true),
            frame::Event::Failed => state.outcome = Some(false),
            _ => {}
        }
    }
}
