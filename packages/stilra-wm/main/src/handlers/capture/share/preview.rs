//! Bounded toplevel capture for the compositor-launched shell panel.

use super::{
    protocol::wm_share_session_v1::{Reason, WmShareSessionV1},
    session::SessionData,
};
use crate::handlers::capture::share::session::ShareSessions as _;
use wm_capture_ops::window::intake::WindowIntake as _;

use crate::handlers::*;
use wm_capture_model::MAX_SESSIONS;
use wm_capture_model::source::{Resolved, ShareSource};
use wm_capture_model::stream::{Purpose, Stream};
use wm_capture_ops::policy::Origin;

use wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_handle_v1 as wlr;

pub(crate) trait SharePreviews {
    fn preview_window(
        &mut self,
        connection: (&Client, &DisplayHandle),
        toplevel: u32,
        max: (u32, u32),
        session: New<WmShareSessionV1>,
        init: &mut DataInit<'_, State>,
    );
}

impl SharePreviews for State {
    fn preview_window(
        &mut self,
        (client, display): (&Client, &DisplayHandle),
        toplevel: u32,
        (max_width, max_height): (u32, u32),
        session: New<WmShareSessionV1>,
        init: &mut DataInit<'_, State>,
    ) {
        let trusted = client
            .get_data::<Origin>()
            .is_some_and(|origin| origin.is_panel(self.session.programs.panel_pid()));

        if !trusted
            || !(1..=320).contains(&max_width)
            || !(1..=200).contains(&max_height)
            || self
                .capture
                .streams
                .iter()
                .filter(|s| s.purpose == Purpose::Preview)
                .count()
                >= MAX_SESSIONS
        {
            init.init(session, SessionData(0)).stopped(Reason::Error);
            return;
        }

        let window = client
            .object_from_protocol_id::<wlr::ZwlrForeignToplevelHandleV1>(display, toplevel)
            .ok();
        let Some(&Data((handle, generation))) =
            window.as_ref().and_then(Resource::data::<Data<(u32, u64)>>)
        else {
            init.init(session, SessionData(0))
                .stopped(Reason::SourceGone);
            return;
        };

        let source = ShareSource::Thumbnail {
            inner: Box::new(ShareSource::Toplevel {
                handle,
                generation: Some(generation),
            }),
            max_width,
            max_height,
        };

        let Resolved::Area(area) = self.resolve(&source) else {
            init.init(session, SessionData(0))
                .stopped(Reason::SourceGone);
            return;
        };

        let size = (max_width as i32, max_height as i32);
        let id = self.capture.allocate_id();
        let object = init.init(session, SessionData(id));
        let mut stream = Stream::new(id, object, client.id(), source, area, true, size, size);
        stream.purpose = Purpose::Preview;
        stream.negotiate(0);
        self.capture.streams.push(stream);
        self.mark_captured();
    }
}
