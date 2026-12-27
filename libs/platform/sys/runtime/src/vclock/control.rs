//! In-process control of the virtual clock (feature `virtual-time-control`; wm's
//! `testing` fixture and the journey harness, never in product builds).
//!
//! A test process that owns its clock page [`freeze`]s it before the first timer is armed:
//! from then on only [`advance`] moves virtual time, so a case sees exactly the time it
//! stepped. [`advance`] re-arms every timer of this process before it returns; due ones
//! fire at once on the real clock, the rest stay disarmed until a later skip.
use std::{io, sync::atomic::Ordering, time::Duration};

use super::{Clock, GENERATION, OFFSET, SHARED_FROZEN, get};

fn clock() -> io::Result<&'static Clock> {
    get().ok_or_else(|| io::Error::other("no virtual clock page (STILRA_VCLOCK)"))
}

/// Stops real time from moving this process's virtual time; idempotent.
pub fn freeze() -> io::Result<()> {
    let clock = clock()?;
    let real = crate::time::monotonic_ns() - clock.offset();
    let _ = clock
        .frozen
        .compare_exchange(0, real.max(1), Ordering::AcqRel, Ordering::Acquire);

    Ok(())
}

/// Freezes (`true`) or releases the clocks of the other processes sharing the page: while
/// frozen, their virtual now moves only by skips, so real time a loaded machine spends
/// between two steps does not advance their animations. Freezing starts at their current
/// virtual now (a frozen clock stays as it is) and releasing lets real time back in;
/// virtual time never goes back.
pub fn freeze_shared(frozen: bool) -> io::Result<()> {
    let clock = clock()?;

    let shared = clock.double(SHARED_FROZEN);
    if frozen {
        // Already frozen keeps its base: re-basing would skip the real time since then.
        let base = crate::time::real_monotonic_ns().max(1);
        if shared
            .compare_exchange(0, base, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Ok(());
        }
    } else {
        shared.store(0, Ordering::Release);
    }
    // Their helpers re-arm every timer against the new rule.
    clock.word(GENERATION).fetch_add(1, Ordering::AcqRel);

    clock.wake_all(GENERATION)
}

/// Skips `dt` of virtual time. Returns once this process's timers are armed against the
/// new time (the acknowledgement: no helper thread is involved); also wakes the helpers of
/// other processes sharing the page.
pub fn advance(dt: Duration) -> io::Result<()> {
    let clock = clock()?;
    let dt = u64::try_from(dt.as_nanos()).map_err(io::Error::other)?;
    clock.double(OFFSET).fetch_add(dt, Ordering::AcqRel);
    clock.word(GENERATION).fetch_add(1, Ordering::AcqRel);
    clock.wake_all(GENERATION)?;

    let timers = clock
        .timers
        .lock()
        .unwrap_or_else(|error| error.into_inner());

    if let Some(rearm) = clock.rearm.get() {
        for (&fd, &deadline) in timers.iter() {
            rearm(fd, clock.real_deadline(deadline));
        }
    }

    Ok(())
}

/// Whether a timer of this process is armed for a virtual deadline that has passed and
/// its expiry was not consumed yet.
pub fn timers_due() -> io::Result<bool> {
    let clock = clock()?;
    let now = crate::time::monotonic_ns();
    let timers = clock
        .timers
        .lock()
        .unwrap_or_else(|error| error.into_inner());

    Ok(timers.values().any(|&deadline| deadline <= now))
}
