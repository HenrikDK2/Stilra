//! Clock formatting helpers.

#[inline]
pub fn hour(clock: &stilra_app::ClockReading, clock12: bool) -> &str {
    if clock12 {
        &clock.hour12
    } else {
        &clock.hour24
    }
}
