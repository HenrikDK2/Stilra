use crate::commit::dmabuf::release::DmabufReleaseStateOps as _;
use crate::render::animation::session::AnimationSessionState as _;
pub mod headless;
pub mod kms;

use crate::State;
use std::cell::RefCell;
use std::io;
use stilra_sys::event::Poll;
use stilra_sys::event::StallWatchdog;

pub(crate) fn initial_frame(
    state: &mut State,
    kms: Option<&mut kms::Session<'_>>,
    headless: &mut headless::Events,
    poll: &Poll,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(kms) = kms {
        state.reveal_login();
        kms.draw(state, None)?;
    } else if state.clock.fake_kms
        && (state.render.gpu.is_some() || stilra_sys::test_var!("WM_TEST_KMS_SEAT").is_some())
    {
        state.reveal_login();
        state
            .render
            .copier
            .prepare(crate::gpu::device(&state.render.gpu));
        headless.draw(state, poll, None)?;
    } else {
        crate::render::gpu::initial_frame(state, poll)?;
    }

    #[cfg(feature = "testing")]
    crate::handlers::test_control::first_frame(state);

    Ok(())
}

/// Draws the next frame on the backend that runs.
pub(crate) fn draw(
    (kms, headless): (&mut Option<kms::Session<'_>>, &mut headless::Events),
    (state, poll): (&mut State, &Poll),
    kms_device: bool,
    input: Option<&mut wayland_server::Display<State>>,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(kms) = kms {
        kms.draw(state, input)?
    } else if !kms_device {
        headless.draw(state, poll, input)?;
    } else {
        // Another session has the display.
        state.release_without_frame();
    }

    #[cfg(feature = "testing")]
    crate::handlers::test_control::after_draw(state);

    Ok(())
}

pub(crate) fn wait_batch(
    headless: &headless::Events,
    devices: Option<&RefCell<kms::devices::Devices>>,
    watchdog: Option<&StallWatchdog>,
    poll: &Poll,
    out: &mut [u64],
) -> io::Result<usize> {
    // Synchronous logind calls may buffer seat signals while reading replies.
    if headless.seat_events_pending()
        || devices.is_some_and(|devices| devices.borrow().seat.has_events())
    {
        if let Some(slot) = out.first_mut() {
            *slot = kms::devices::TOKEN;
            return Ok(1);
        }
        return Ok(0);
    }

    match watchdog {
        Some(watchdog) => watchdog.wait_batch(poll, out),
        None => poll.wait_batch(out),
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    /// A console switch drops the KMS session, so nobody else releases buffers meanwhile.
    #[stilra_unit::test]
    fn buffers_replaced_while_another_session_has_the_display_are_released() {
        let mut scene = crate::testing::scene::Scene::new(1);
        let poll = Poll::new().unwrap();
        let mut headless = headless::Events::new(&poll, 60, None, None, false).unwrap();

        for _ in 0..3 {
            let buffer = scene.test_buffer(0);
            let id = wayland_server::Resource::id(&buffer).protocol_id();
            scene.state.sync.release.retire(Some(buffer));
            draw(
                (&mut None, &mut headless),
                (&mut scene.state, &poll),
                true,
                None,
            )
            .unwrap();
            assert_eq!(scene.released(), [(0, id)]);
        }
    }
}
