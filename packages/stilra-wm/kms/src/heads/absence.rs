//! When a monitor that is no longer connected counts as unplugged.
//!
//! Many DisplayPort monitors drop off the bus in standby and come back seconds after the
//! wake. Their windows, workspaces and positions must not move meanwhile, so a monitor
//! that is missing while the screens are off, or soon after they came on, gets time to
//! return. Nobody has to notice that it went: the look after the wake may be the first.

#[cfg(test)]
mod tests;

/// Time a monitor has to come back once the screens are on again.
const RETURN_NS: u64 = 5_000_000_000;

/// What to do about a monitor that is missing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// It was pulled out, or did not come back.
    Unplugged,
    /// It may return; look again at this time.
    Wait(u64),
    /// The screens are off. The time to return starts when they come on.
    Asleep,
}

/// Judges a missing monitor. `lit_since` is the time the screens came on, or the display
/// came back from another console; `None` while they are off.
pub fn verdict(lit_since: Option<u64>, now: u64) -> Verdict {
    match lit_since.map(|since| since.saturating_add(RETURN_NS)) {
        None => Verdict::Asleep,
        Some(until) if now < until => Verdict::Wait(until),
        Some(_) => Verdict::Unplugged,
    }
}
