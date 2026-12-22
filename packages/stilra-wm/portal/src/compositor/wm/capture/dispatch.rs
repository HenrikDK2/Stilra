//! Session and pool events become [`CaptureEvent`]s in arrival order.
//! Events of objects no longer current for their key are dropped; dropping
//! them closes any fd they carry.
use super::{Captures, PoolData};
use crate::{
    capture::{CaptureEvent, Key, reason},
    compositor::protocol::share::{
        wm_share_pool_v1::{self, WmSharePoolV1},
        wm_share_session_v1::{self, WmShareSessionV1},
        wm_share_source_v1::{self, WmShareSourceV1},
    },
    compositor::wm::{State, WmEvent},
};

use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};

impl Captures {
    fn is_current_session(&self, key: Key, session: &WmShareSessionV1) -> bool {
        self.sessions
            .get(&key)
            .is_some_and(|capture| capture.session == *session)
    }

    fn is_current_pool(&self, data: &PoolData) -> bool {
        self.sessions.get(&data.key).is_some_and(|capture| {
            capture.pool.is_some() && capture.pool_generation == data.generation
        })
    }
}

/// 64-bit protocol values arrive as two uints, high word first.
fn join_words(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

/// Raw value of a protocol enum argument, known or not.
fn enum_value<T: Into<u32>>(value: WEnum<T>) -> u32 {
    match value {
        WEnum::Value(known) => known.into(),
        WEnum::Unknown(raw) => raw,
    }
}

impl Dispatch<WmShareSessionV1, Key> for State {
    fn event(
        state: &mut Self,
        session: &WmShareSessionV1,
        event: wm_share_session_v1::Event,
        key: &Key,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let key = *key;

        if !state.captures.is_current_session(key, session) {
            return;
        }

        let capture_event = match event {
            wm_share_session_v1::Event::Constraints {
                stream_width,
                stream_height,
                max_width,
                max_height,
            } => CaptureEvent::Constraints {
                stream_width,
                stream_height,
                max_width,
                max_height,
            },
            wm_share_session_v1::Event::Format { fourcc } => CaptureEvent::Format { fourcc },
            wm_share_session_v1::Event::Modifier {
                fourcc,
                modifier_hi,
                modifier_lo,
            } => CaptureEvent::Modifier {
                fourcc,
                modifier: join_words(modifier_hi, modifier_lo),
            },
            wm_share_session_v1::Event::Policy {
                share_dmabuf,
                keepalive_ms,
            } => CaptureEvent::Policy {
                share_dmabuf: share_dmabuf != 0,
                keepalive_ms,
            },
            wm_share_session_v1::Event::Done { serial } => CaptureEvent::Done { serial },
            wm_share_session_v1::Event::State { state } => CaptureEvent::State {
                state: enum_value(state),
            },
            wm_share_session_v1::Event::StopViewer { viewer_id } => {
                CaptureEvent::StopViewer { viewer_id }
            }
            wm_share_session_v1::Event::Stopped { reason } => {
                // wm already ended it; the stop request only frees the object.
                state.captures.stop(key, reason::CLIENT);

                CaptureEvent::Stopped {
                    reason: enum_value(reason),
                }
            }
            wm_share_session_v1::Event::Cursor { x, y, image_serial } => CaptureEvent::Cursor {
                x,
                y,
                serial: image_serial,
            },
            wm_share_session_v1::Event::CursorImage {
                fd,
                width,
                height,
                hotspot_x,
                hotspot_y,
                serial,
            } => CaptureEvent::CursorImage {
                fd,
                width,
                height,
                hotspot_x,
                hotspot_y,
                serial,
            },
            _ => return,
        };

        state.events.push(WmEvent::Capture {
            key,
            event: capture_event,
        });
    }
}

impl Dispatch<WmSharePoolV1, PoolData> for State {
    fn event(
        state: &mut Self,
        _: &WmSharePoolV1,
        event: wm_share_pool_v1::Event,
        data: &PoolData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if !state.captures.is_current_pool(data) {
            return;
        }

        let capture_event = match event {
            wm_share_pool_v1::Event::SlotMemfd {
                slot,
                fd,
                offset,
                stride,
                size,
            } => CaptureEvent::SlotMemfd {
                slot,
                fd,
                offset,
                stride,
                size,
            },
            wm_share_pool_v1::Event::SlotDmabuf {
                slot,
                plane,
                fd,
                offset,
                stride,
            } => CaptureEvent::SlotDmabuf {
                slot,
                plane,
                fd,
                offset,
                stride,
            },
            wm_share_pool_v1::Event::Done {
                fourcc,
                modifier_hi,
                modifier_lo,
                width,
                height,
            } => CaptureEvent::PoolDone {
                fourcc,
                modifier: join_words(modifier_hi, modifier_lo),
                width,
                height,
            },
            wm_share_pool_v1::Event::AllocFailed => CaptureEvent::AllocFailed,
            wm_share_pool_v1::Event::Damage {
                x,
                y,
                width,
                height,
            } => CaptureEvent::Damage {
                x,
                y,
                width,
                height,
            },
            wm_share_pool_v1::Event::Ready {
                slot,
                crop_x,
                crop_y,
                crop_width,
                crop_height,
                pts_hi,
                pts_lo,
                seq,
            } => {
                let pts = join_words(pts_hi, pts_lo);
                stilra_app::profiling::wire_milestone("service:portal-frame-ready", || {
                    let session = &state.captures.sessions[&data.key].session;
                    [
                        data.key,
                        u64::from(session.id().protocol_id()),
                        u64::from(seq),
                        pts,
                    ]
                });
                CaptureEvent::Ready {
                    slot,
                    crop_x,
                    crop_y,
                    crop_width,
                    crop_height,
                    pts,
                    seq,
                }
            }
            wm_share_pool_v1::Event::CaptureFailed { slot, reason } => {
                CaptureEvent::CaptureFailed {
                    slot,
                    reason: enum_value(reason),
                }
            }
            // Events from a newer protocol revision.
            _ => return,
        };

        state.events.push(WmEvent::Capture {
            key: data.key,
            event: capture_event,
        });
    }
}

/// Sources have no events; the portal destroys them right after use.
impl Dispatch<WmShareSourceV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &WmShareSourceV1,
        _: wm_share_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
