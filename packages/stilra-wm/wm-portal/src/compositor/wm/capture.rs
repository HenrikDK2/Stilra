//! Capture side of the `wm_share_v1` connection: applies the stream
//! producer's [`WmRequest`]s to sources, sessions and pools. Session and pool
//! events become [`CaptureEvent`]s in `dispatch`.
#[path = "capture/dispatch.rs"]
mod dispatch;

use super::{State, WmEvent, WmLink, topology};
use crate::{
    capture::{CaptureEvent, CaptureSource, Key, WmRequest, reason},
    protocol::share::{
        wm_share_pool_v1::WmSharePoolV1,
        wm_share_session_v1::{self, WmShareSessionV1},
        wm_share_source_v1::WmShareSourceV1,
        wm_share_v1::{self, WmShareV1},
    },
};

use std::collections::HashMap;
use wayland_client::QueueHandle;

/// Wayland objects of every live capture, plus pending topology feeds.
#[derive(Default)]
pub(super) struct Captures {
    sessions: HashMap<Key, Capture>,
    pub(super) feeds: topology::TopologyFeeds,
    /// Source of pool generations; never reused, so events of a replaced pool
    /// stay recognizable even after its key starts a new session.
    next_pool_generation: u64,
}

struct Capture {
    session: WmShareSessionV1,
    /// Current pool; `None` until the first `BufferPool`.
    pool: Option<WmSharePoolV1>,
    pool_generation: u64,
}

/// User data of a pool object: events count only while `generation` is the
/// current pool of `key`.
pub(super) struct PoolData {
    key: Key,
    generation: u64,
}

impl WmLink {
    /// Applies `requests` in order, then flushes once. Without the
    /// `wm_share_v1` global every request is ignored.
    pub fn apply(&mut self, requests: impl IntoIterator<Item = WmRequest>) {
        let Some(share) = self.state.share.clone() else {
            return;
        };

        let queue = self.queue.handle();

        for request in requests {
            self.state.apply_request(&share, &queue, request);
        }

        self.flush();
    }
}

impl State {
    fn apply_request(&mut self, share: &WmShareV1, queue: &QueueHandle<Self>, request: WmRequest) {
        match request {
            WmRequest::QueryTopology { key } => self.captures.feeds.query(share, queue, key),
            session @ WmRequest::CreateSession { .. } => {
                self.create_session(share, queue, session, false)
            }
            WmRequest::CreateStill {
                key,
                source,
                app_id,
            } => {
                let session = still_session(key, source, app_id);

                self.create_session(share, queue, session, true)
            }
            pool @ WmRequest::BufferPool { .. } => self.captures.replace_pool(queue, pool),
            WmRequest::Capture { key, slot } => {
                if let Some(pool) = self.captures.pool(key) {
                    pool.capture(slot);
                }
            }
            WmRequest::Refresh { key } => {
                if let Some(session) = self.captures.session(key) {
                    session.refresh();
                }
            }
            WmRequest::Pause { key, on } => {
                if let Some(session) = self.captures.session(key) {
                    session.pause(u32::from(on));
                }
            }
            WmRequest::ViewerAdded {
                key,
                viewer_id,
                name,
            } => {
                if let Some(session) = self.captures.session(key) {
                    session.viewer_added(viewer_id, name);
                }
            }
            WmRequest::ViewerRemoved { key, viewer_id } => {
                if let Some(session) = self.captures.session(key) {
                    session.viewer_removed(viewer_id);
                }
            }
            WmRequest::Transport { key, memory } => {
                if let Some(session) = self.captures.session(key) {
                    session.transport(memory);
                }
            }
            WmRequest::Stop { key, reason } => self.captures.stop(key, reason),
        }
    }

    /// Creates the source and session of a [`WmRequest::CreateSession`],
    /// then destroys the source objects (the session keeps what it
    /// resolved). A key that already has a session stops it first. Values
    /// outside the protocol enums end the capture with [`reason::ERROR`]
    /// instead of a protocol error. `still` wraps the source in a
    /// `still_source`.
    fn create_session(
        &mut self,
        share: &WmShareV1,
        queue: &QueueHandle<Self>,
        request: WmRequest,
        still: bool,
    ) {
        let WmRequest::CreateSession {
            key,
            source,
            switchable,
            cursor_mode,
            size_mode,
            stream_width,
            stream_height,
            app_id,
            label,
        } = request
        else {
            return;
        };

        self.captures.stop(key, reason::CLIENT);

        let cursor_mode = wm_share_v1::CursorMode::try_from(cursor_mode);
        let size_mode = wm_share_v1::SizeMode::try_from(size_mode);
        let base = create_source(share, queue, &source);

        let (Ok(cursor_mode), Ok(size_mode), Some(base)) = (cursor_mode, size_mode, base) else {
            let event = CaptureEvent::Stopped {
                reason: reason::ERROR,
            };

            self.events.push(WmEvent::Capture { key, event });
            return;
        };

        let source = if switchable {
            let wrapper = share.switchable_source(&base, queue, ());

            base.destroy();
            wrapper
        } else if still {
            let wrapper = share.still_source(&base, queue, ());

            base.destroy();
            wrapper
        } else {
            base
        };

        let session = share.create_session(
            &source,
            cursor_mode,
            size_mode,
            stream_width,
            stream_height,
            app_id,
            label,
            queue,
            key,
        );

        source.destroy();

        let capture = Capture {
            session,
            pool: None,
            pool_generation: 0,
        };

        self.captures.sessions.insert(key, capture);
    }
}

/// The session request of a still: hidden cursor, fit, size chosen by wm.
fn still_session(key: Key, source: CaptureSource, app_id: String) -> WmRequest {
    WmRequest::CreateSession {
        key,
        source,
        switchable: false,
        cursor_mode: wm_share_v1::CursorMode::Hidden as u32,
        size_mode: wm_share_v1::SizeMode::Fit as u32,
        stream_width: 0,
        stream_height: 0,
        app_id,
        label: String::new(),
    }
}

/// `None` for an ultrawide part outside the protocol enum.
fn create_source(
    share: &WmShareV1,
    queue: &QueueHandle<State>,
    source: &CaptureSource,
) -> Option<WmShareSourceV1> {
    let source = match source {
        CaptureSource::Output { name } => share.output_source(name.clone(), queue, ()),
        CaptureSource::Toplevel { handle } => share.toplevel_source(*handle, queue, ()),
        CaptureSource::Region {
            output,
            x,
            y,
            width,
            height,
            pin,
        } => share.region_source(output.clone(), *x, *y, *width, *height, *pin, queue, ()),
        CaptureSource::Ultrawide { output, part } => {
            let part = wm_share_v1::UltrawidePart::try_from(*part).ok()?;

            share.ultrawide_source(output.clone(), part, queue, ())
        }
    };

    Some(source)
}

impl Captures {
    fn session(&self, key: Key) -> Option<&WmShareSessionV1> {
        self.sessions.get(&key).map(|capture| &capture.session)
    }

    fn pool(&self, key: Key) -> Option<&WmSharePoolV1> {
        self.sessions.get(&key)?.pool.as_ref()
    }

    /// Creates the pool of a [`WmRequest::BufferPool`] and destroys the
    /// key's previous pool. Unknown keys are ignored.
    fn replace_pool(&mut self, queue: &QueueHandle<State>, request: WmRequest) {
        let WmRequest::BufferPool {
            key,
            serial,
            slots,
            fourcc,
            modifiers,
            memory,
            max_width,
            max_height,
        } = request
        else {
            return;
        };

        let Some(capture) = self.sessions.get_mut(&key) else {
            return;
        };

        // The protocol array carries each modifier as a native-endian u64.
        let modifier_bytes = modifiers
            .iter()
            .flat_map(|modifier| modifier.to_ne_bytes())
            .collect();

        self.next_pool_generation += 1;

        let generation = self.next_pool_generation;
        let data = PoolData { key, generation };

        let pool = capture.session.buffer_pool(
            serial,
            slots,
            fourcc,
            modifier_bytes,
            memory,
            max_width,
            max_height,
            queue,
            data,
        );

        if let Some(previous) = capture.pool.replace(pool) {
            previous.destroy();
        }

        capture.pool_generation = generation;
    }

    /// Destroys the pool, stops the session with `reason` and forgets the
    /// key. Unknown keys are ignored; unknown reasons are sent as `error`.
    fn stop(&mut self, key: Key, reason: u32) {
        let Some(capture) = self.sessions.remove(&key) else {
            return;
        };

        if let Some(pool) = capture.pool {
            pool.destroy();
        }

        let reason = wm_share_session_v1::Reason::try_from(reason)
            .unwrap_or(wm_share_session_v1::Reason::Error);

        capture.session.stop(reason);
    }
}
