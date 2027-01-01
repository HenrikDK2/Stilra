pub(crate) use wm_session::idle::screensaver::{ScreenSaver, TOKEN};

use stilra_sys::event::Poll;

pub(crate) fn dispatch(service: &mut Option<ScreenSaver>, state: &mut crate::State, poll: &Poll) {
    if let Some(mut connected) = service.take() {
        state.session.idle.screensaver_inhibited = match connected.ready(poll) {
            Ok(inhibited) => {
                *service = Some(connected);
                inhibited
            }
            Err(_) => false,
        };
    }
}
