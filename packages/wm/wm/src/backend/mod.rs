pub mod headless;
pub mod kms;
pub mod nested;
pub(crate) mod sprite;

use std::{cell::RefCell, io};
use stilra_sys::event::{Poll, StallWatchdog};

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
