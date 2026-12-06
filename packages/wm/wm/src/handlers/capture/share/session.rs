//! `wm_share_session_v1` and `wm_share_pool_v1`: negotiation, pools, arming, retarget.

use super::{
    pool::PoolRequest,
    protocol::{
        wm_share_pool_v1::CaptureError,
        wm_share_session_v1::{self as session, Reason, WmShareSessionV1},
        wm_share_source_v1::WmShareSourceV1,
        wm_share_v1::{self as manager, CursorMode, SizeMode, WmShareV1},
    },
};

use crate::capture::{
    CaptureEvent, StopReason, Stream,
    source::{Desktop, Resolved, ShareSource},
    stream::stream_size,
    stream_cursor::{Mode, StreamCursor},
};

use crate::handlers::*;

use crate::trace::Event;
use wayland_server::backend::ClientId;

/// DRM fourcc of the SDR stream format: little-endian B, G, R, X bytes.
pub(super) const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");

/// DRM_FORMAT_MOD_LINEAR, the only modifier of udmabuf slots.
pub(super) const LINEAR: u64 = 0;

/// Arguments of `create_session` the stream needs.
pub(super) struct Create<'a> {
    /// App name for the panel's LIVE popover; may be empty.
    pub(super) app: &'a str,
    pub(super) source: &'a WmShareSourceV1,
    pub(super) cursor_mode: WEnum<CursorMode>,
    pub(super) size_mode: WEnum<SizeMode>,
    pub(super) requested: (u32, u32),
    /// Frontend app id; selects the per-app `share-dmabuf` policy.
    pub(super) app_id: &'a str,
}

/// User data of a session: its stream id; 0 for sessions stopped at creation.
pub(crate) struct SessionData(pub(super) u32);

/// User data of a pool: the stream it belongs to.
pub(crate) struct PoolData(pub(super) u32);

impl State {
    pub(super) fn create_stream(
        &mut self,
        client: &Client,
        bind: &WmShareV1,
        id: New<WmShareSessionV1>,
        request: &Create<'_>,
        init: &mut DataInit<'_, Self>,
    ) {
        let cursor = match request.cursor_mode {
            WEnum::Value(mode) => mode as u32 & super::CURSOR_MODES != 0,
            WEnum::Unknown(_) => false,
        };

        let fit = match request.size_mode {
            WEnum::Value(SizeMode::Fit) => true,
            WEnum::Value(SizeMode::Resize) => false,
            _ => {
                bind.post_error(manager::Error::BadMode, "unknown size mode");
                return;
            }
        };

        if !cursor {
            bind.post_error(manager::Error::BadMode, "cursor mode not offered");
            return;
        }

        let Some(source) = request.source.data::<ShareSource>().cloned() else {
            return;
        };

        let area = match self.resolve(&source) {
            Resolved::Area(area) => area,
            Resolved::Gone => {
                init.init(id, SessionData(0)).stopped(Reason::SourceGone);
                return;
            }
        };

        // Switchable sources always fit, so the pool maximum is the stream size.
        let fit = fit || matches!(source, ShareSource::Switchable(_));
        let size = stream_size(
            &source,
            area,
            request.requested,
            self.share.settings.stream_size,
        );

        let max = if !fit && source.content().pinned() {
            (self.w, self.h)
        } else {
            size
        };

        let stream_id = self.capture.allocate_id();
        let object = init.init(id, SessionData(stream_id));
        let label = source.label(&self.desktop());
        let mut stream = Stream::new(stream_id, object, client.id(), source, area, fit, size, max);
        stream.dmabuf = wm_core::config::App::share_dmabuf(&self.apps, request.app_id);

        if let WEnum::Value(mode) = request.cursor_mode {
            stream.cursor = StreamCursor::new(Mode::from_protocol(mode));
        }

        stream.pq_offered = stream.offers_pq(self.hdr_capture_available());
        negotiate(&mut stream, self.share.settings.keepalive_ms);

        if stream.traced() {
            self.remember_region(&stream.source);
            self.panel_stream_started(
                stream_id,
                request.app.to_owned(),
                crate::handlers::panel::capture::source_text(&label),
            );
            self.trace.push(Event::Capture(CaptureEvent::Portal {
                id: stream_id,
                source: label,
            }));
        }

        let window = stream.window.is_some();
        self.capture.streams.push(stream);

        if window {
            self.mark_captured();
        }

        // Recompose once: direct scanout and HDR surface paths switch to `State.frame`.
        self.dirty.add(self.bounds());
    }

    pub(crate) fn resolve(&self, source: &ShareSource) -> Resolved {
        source.resolve(&self.desktop())
    }

    /// Stop a stream wm ends: fail pending captures, then send `stopped`.
    pub(crate) fn stop_stream(&mut self, id: u32, reason: StopReason) {
        if let Some(stream) = self.end_stream(id, reason) {
            stream.object.stopped(protocol_reason(reason));
        }
    }

    /// Stop every stream of `client` that `filter` selects.
    pub(crate) fn stop_client_streams(
        &mut self,
        client: &ClientId,
        filter: impl Fn(&Stream) -> bool,
    ) {
        while let Some(id) = self
            .capture
            .streams
            .iter()
            .find(|stream| stream.owner == *client && filter(stream))
            .map(|stream| stream.id)
        {
            self.stop_stream(id, StopReason::Client);
        }
    }

    /// Remove a stream; its pool turns inert and pending captures get `capture_failed(stale)`.
    fn end_stream(&mut self, id: u32, reason: StopReason) -> Option<Stream> {
        let index = self.capture.streams.iter().position(|s| s.id == id)?;
        let mut stream = self.capture.streams.remove(index);

        let window = stream.window.take();

        if window.is_some() {
            self.mark_captured();
        }

        fail_pending(&mut stream);

        // Unmapping slot or window pixels runs on the capture worker.
        let ring = stream.ring.take();
        self.capture.jobs.release(&self.dma_poll, (ring, window));

        if stream.traced() {
            self.panel_capture_ended(id);
            self.trace
                .push(Event::Capture(CaptureEvent::Stop { id, reason }));
        }

        // Direct scanout and HDR output paths may resume.
        self.dirty.add(self.bounds());

        Some(stream)
    }
}

/// Send constraints, format, modifier, policy and done with the next serial.
pub(crate) fn negotiate(stream: &mut Stream, keepalive_ms: u32) {
    let object = &stream.object;
    object.constraints(
        stream.size.0 as u32,
        stream.size.1 as u32,
        stream.max.0 as u32,
        stream.max.1 as u32,
    );
    object.format(XRGB8888);

    if stream.pq_offered {
        object.format(crate::capture::hdr_stream::XR30);
    }

    // udmabuf slots are plain linear memory.
    if stream.dmabuf && crate::capture::ring::udmabuf_usable() {
        object.modifier(XRGB8888, (LINEAR >> 32) as u32, LINEAR as u32);
    }

    // Per-app keepalive arrives with the app keys.
    object.policy(stream.dmabuf.into(), keepalive_ms);
    stream.serial += 1;
    object.done(stream.serial);
}

pub(super) fn fail_pending(stream: &mut Stream) {
    let (Some(ring), Some(pool)) = (&mut stream.ring, &stream.pool) else {
        return;
    };

    for slot in ring.disarm_all() {
        pool.capture_failed(slot, CaptureError::Stale);
    }
}

fn protocol_reason(reason: StopReason) -> Reason {
    match reason {
        StopReason::Client => Reason::Client,
        StopReason::User => Reason::User,
        StopReason::Version => Reason::Version,
        StopReason::SourceGone => Reason::SourceGone,
        StopReason::Error => Reason::Error,
        StopReason::Denied => Reason::Denied,
    }
}

impl Dispatch<WmShareSessionV1, SessionData> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &WmShareSessionV1,
        request: session::Request,
        data: &SessionData,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let session::Request::BufferPool {
            id,
            serial,
            slots,
            fourcc,
            modifiers,
            memory,
            max_width,
            max_height,
        } = request
        {
            let pool = init.init(id, PoolData(data.0));

            // An array of native-endian u64 modifiers.
            let linear = modifiers
                .as_chunks::<{ size_of::<u64>() }>()
                .0
                .iter()
                .any(|word| u64::from_ne_bytes(*word) == LINEAR);

            let request = PoolRequest {
                serial,
                slots,
                fourcc,
                linear,
                memory,
                max: (max_width, max_height),
            };

            state.buffer_pool(object, data.0, pool, &request);
            return;
        }

        let Some(stream) = state.capture.stream_mut(data.0) else {
            return;
        };

        match request {
            session::Request::Stop { reason } => {
                let reason = match reason {
                    WEnum::Value(Reason::Version) => StopReason::Version,
                    WEnum::Value(Reason::Error) => StopReason::Error,
                    _ => StopReason::Client,
                };

                state.end_stream(data.0, reason);
            }
            session::Request::Refresh => stream.damage_all(),
            session::Request::Retarget { source } => state.retarget(object, data.0, &source),
            session::Request::Pause { on } => {
                stream.paused = on != 0;
                state.panel_capture_state_changed();
            }
            session::Request::ViewerAdded { viewer_id, name } => {
                state.panel_viewer_added(data.0, viewer_id, name);
            }
            session::Request::ViewerRemoved { viewer_id } => {
                state.panel_viewer_removed(data.0, viewer_id);
            }
            _ => {}
        }
    }

    fn destroyed(state: &mut Self, _: ClientId, _: &WmShareSessionV1, data: &SessionData) {
        state.end_stream(data.0, StopReason::Client);
    }
}

impl State {
    fn retarget(&mut self, object: &WmShareSessionV1, id: u32, source: &WmShareSourceV1) {
        let Some(new) = source.data::<ShareSource>().cloned() else {
            return;
        };

        if matches!(new, ShareSource::Thumbnail { .. } | ShareSource::Still(_)) {
            object.post_error(
                session::Error::BadSource,
                "retarget to a thumbnail or still",
            );
            return;
        }

        let content = new.content().clone();

        let resolved = self.resolve(&content);

        let Some(stream) = self.capture.stream_mut(id) else {
            return;
        };

        // A switchable stream stays switchable after replacing its source.
        let source = match stream.source {
            ShareSource::Switchable(_) => ShareSource::Switchable(Box::new(content)),
            _ => content,
        };

        let old_window = stream.window.take();
        let window = old_window.is_some() || source.window().is_some();
        stream.retarget(source, resolved);

        if let Some(old_window) = old_window {
            self.capture.jobs.release(&self.dma_poll, old_window);
        }

        if window {
            self.mark_captured();
        }
    }
}

impl State {
    /// What sources resolve against: the output and mapped toplevel rectangles.
    pub(crate) fn desktop(&self) -> Desktop<'_> {
        Desktop {
            outputs: &self.outputs,
            surfaces: &self.surfaces,
        }
    }
}
