//! Route preview protocol events to their owning popup.

use super::{Previews, State};
use stilra_share_protocol::client::{wm_share_pool_v1 as pool, wm_share_session_v1 as session};
use wayland_client::{Connection, Dispatch, QueueHandle};

impl Previews {
    /// The popup has painted the latest pictures, so the windows may draw the next ones.
    pub fn capture_next(&mut self) {
        for (_, thumbnail) in &mut self.sources {
            thumbnail.capture_next();
        }
    }
}

impl Dispatch<session::WmShareSessionV1, u32> for State {
    fn event(
        state: &mut Self,
        object: &session::WmShareSessionV1,
        event: session::Event,
        output: &u32,
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let Some(screen) = state.screens.get_mut(*output)
            && let Some(previews) = &mut screen.previews
            && let Some((_, thumbnail)) = previews
                .sources
                .iter_mut()
                .find(|(_, thumbnail)| thumbnail.owns_session(object))
            && thumbnail.session_event(object, event, queue, *output)
        {
            screen.dirty_previews();
        }
    }
}

impl Dispatch<pool::WmSharePoolV1, u32> for State {
    fn event(
        state: &mut Self,
        object: &pool::WmSharePoolV1,
        event: pool::Event,
        output: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(screen) = state.screens.get_mut(*output)
            && let Some(previews) = &mut screen.previews
            && let Some((_, thumbnail)) = previews
                .sources
                .iter_mut()
                .find(|(_, thumbnail)| thumbnail.owns_pool(object))
            && thumbnail.pool_event(object, event)
            && let Some(popup) = screen.preview_popup()
        {
            popup.shown.outdated = true;
        }
    }
}
