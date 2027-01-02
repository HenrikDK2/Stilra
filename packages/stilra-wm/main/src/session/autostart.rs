//! Lives in `wm_capture_ops::autostart`; its tests need the whole compositor.
pub(crate) use wm_capture_ops::autostart::*;

#[cfg(feature = "unit-tests")]
use std::{
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};
#[cfg(feature = "unit-tests")]
use stilra_sys::event::Poll;

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn a_silent_launcher_holds_programs_back_for_ten_seconds() {
        let poll = Poll::new().unwrap();
        let mut autostart = Autostart::new(&poll, 1).unwrap();
        let (link, _launcher) = UnixStream::pair().unwrap();
        let before = Instant::now();
        autostart.wait_for(Some(link), &poll).unwrap();

        let limit = autostart.next().unwrap();
        assert!(limit >= before + Duration::from_secs(10));
        assert!(limit <= Instant::now() + Duration::from_secs(10));
    }
}
