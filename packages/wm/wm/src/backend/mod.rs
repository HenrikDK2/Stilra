pub mod headless;
pub mod kms;
pub mod nested;
pub(crate) mod sprite;

use crate::State;
use std::{cell::RefCell, io};
use stilra_sys::event::{Poll, StallWatchdog};

pub(crate) fn initial_frame(
    state: &mut State,
    kms: Option<&mut kms::Session<'_>>,
    headless: &mut headless::Events,
    poll: &Poll,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(kms) = kms {
        kms.open_inputs(state)?;
        kms.draw(state)?;
    } else if state.fake_kms_clock
        && (state.gpu.is_some() || std::env::var_os("WM_TEST_KMS_SEAT").is_some())
    {
        state.copier.prepare(state.gpu.as_ref());
        headless.draw(state, poll, false)?;
    } else {
        crate::render::gpu::initial_frame(state, poll)?;
    }

    #[cfg(feature = "testing")]
    crate::handlers::test_control::first_frame(state);

    Ok(())
}

/// Draws the next frame on the backend that runs.
pub(crate) fn draw(
    (kms, nested, headless): (
        &mut Option<kms::Session<'_>>,
        &mut Option<nested::Host>,
        &mut headless::Events,
    ),
    (state, poll): (&mut State, &Poll),
    (kms_device, measure): (bool, bool),
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(kms) = kms {
        kms.draw(state)?
    } else if let Some(nested) = nested {
        nested.draw(state)?;
    } else if !kms_device {
        headless.draw(state, poll, measure)?;
    }

    #[cfg(feature = "testing")]
    crate::handlers::test_control::after_draw(state);

    Ok(())
}

pub(crate) fn wait(
    headless: &headless::Events,
    devices: Option<&RefCell<kms::devices::Devices>>,
    watchdog: Option<&StallWatchdog>,
    poll: &Poll,
) -> io::Result<u64> {
    // Synchronous logind calls may buffer seat signals while reading replies.
    if headless.seat_events_pending()
        || devices.is_some_and(|devices| devices.borrow().seat.has_events())
    {
        return Ok(kms::devices::TOKEN);
    }

    match watchdog {
        Some(watchdog) => watchdog.wait(poll),
        None => poll.wait(),
    }
}
