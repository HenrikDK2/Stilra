//! Event handlers: store what wm sends until a command or `poll` reads it.
use std::mem;
use stilra_wlclient::ignore_registry;

use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, event_created_child};

use super::protocol::{
    wm_share_consent_v1::{self as consent, WmShareConsentV1},
    wm_share_pool_v1::{self as pool, WmSharePoolV1},
    wm_share_session_v1::{self as session, WmShareSessionV1},
    wm_share_source_v1::WmShareSourceV1,
    wm_share_v1::{self as share, WmShareV1},
};

use super::{Allocation, Delivery, Frame, PoolTag, Portal, Rect, Size, Slot};

impl Portal {
    /// Records `config` and `private` as events only after the bind snapshot.
    fn note_after_bind(&mut self, token: String) {
        if self.bound {
            self.events.push(token);
        }
    }

    /// Queue a `ready` or `capture_failed` for `wait` and list it for `poll`.
    fn deliver(&mut self, tag: &PoolTag, slot: u32, frame: Result<Frame, u32>) {
        let session = &tag.session;
        let kind = if frame.is_ok() { "ready" } else { "failed" };
        self.events.push(format!("{kind}:{session}:{slot}"));

        self.deliveries.push_back(Delivery {
            session: session.clone(),
            generation: tag.generation,
            slot,
            frame,
        });
    }
}

impl Dispatch<WmShareV1, ()> for Portal {
    fn event(
        state: &mut Self,
        _: &WmShareV1,
        event: share::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            share::Event::Capabilities {
                cursor_modes,
                memory,
            } => {
                state.cursor_modes = cursor_modes;
                state.memory = memory;
            }
            share::Event::Config {
                max_fps,
                stream_size,
                size_mode,
                remember,
                keepalive_ms,
                hide_notifications,
                border,
            } => {
                state.config = vec![
                    max_fps,
                    stream_size.into(),
                    size_mode.into(),
                    remember.into(),
                    keepalive_ms,
                    hide_notifications,
                    border,
                ];
                state.note_after_bind("config".to_owned());
            }
            share::Event::Private { on } => {
                state.private = on;
                state.note_after_bind(format!("private:{on}"));
            }
            notification @ (share::Event::PickerRequest { .. }
            | share::Event::ScopeRequest { .. }
            | share::Event::RevokeGrant { .. }
            | share::Event::ShortcutStatus { .. }
            | share::Event::ShortcutActivated { .. }) => state.note_notification(notification),
            share::Event::ConsentRequest {
                id,
                exe,
                app_id,
                source_kind,
                source_label,
            } => {
                let kind = u32::from(source_kind);
                let token = format!("consent:{exe}:{app_id}:{kind}:{source_label}");
                state.events.push(token);
                state.consents.push_back(id);
            }
            other => panic!("unexpected wm_share_v1 event {other:?}"),
        }
    }

    event_created_child!(Portal, WmShareV1, [
        share::EVT_CONSENT_REQUEST_OPCODE => (WmShareConsentV1, ()),
    ]);
}

impl Dispatch<WmShareSessionV1, String> for Portal {
    fn event(
        state: &mut Self,
        _: &WmShareSessionV1,
        event: session::Event,
        name: &String,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(stream) = state.streams.get_mut(name) else {
            return;
        };

        match event {
            session::Event::Constraints {
                stream_width,
                stream_height,
                max_width,
                max_height,
            } => {
                stream.offer.stream = Size {
                    width: stream_width,
                    height: stream_height,
                };
                stream.offer.max = Size {
                    width: max_width,
                    height: max_height,
                };
            }
            session::Event::Format { fourcc } => stream.offer.formats.push(fourcc),
            session::Event::Modifier {
                fourcc,
                modifier_hi,
                modifier_lo,
            } => {
                let modifier = u64::from(modifier_hi) << 32 | u64::from(modifier_lo);
                stream.offer.modifiers.push((fourcc, modifier));
            }
            session::Event::Policy {
                share_dmabuf,
                keepalive_ms,
            } => {
                stream.offer.share_dmabuf = share_dmabuf;
                stream.offer.keepalive_ms = keepalive_ms;
            }
            session::Event::Done { serial } => {
                stream.serial = serial;
                stream.agreed = mem::take(&mut stream.offer);

                // The first sequence answers `session`; later ones are renegotiations.
                if stream.negotiating {
                    stream.negotiating = false;
                } else {
                    state.events.push(format!("done:{name}:{serial}"));
                }
            }
            session::Event::State { state: effective } => {
                state
                    .events
                    .push(format!("state:{name}:{}", u32::from(effective)));
            }
            session::Event::Stopped { reason } => {
                let reason = u32::from(reason);
                stream.stopped = Some(reason);

                if stream.negotiating {
                    stream.negotiating = false;
                } else {
                    state.events.push(format!("stopped:{name}:{reason}"));
                }
            }
            session::Event::StopViewer { viewer_id } => {
                state.events.push(format!("stop-viewer:{name}:{viewer_id}"));
            }
            event @ (session::Event::Cursor { .. } | session::Event::CursorImage { .. }) => {
                state.note_cursor(name, &event);
            }
            _ => {}
        }
    }
}

impl Dispatch<WmSharePoolV1, PoolTag> for Portal {
    fn event(
        state: &mut Self,
        _: &WmSharePoolV1,
        event: pool::Event,
        tag: &PoolTag,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let name = tag.session.as_str();

        let Some(stream) = state.streams.get_mut(name) else {
            return;
        };

        // While a replacement is pending the previous pool can still deliver frames.
        let current = stream
            .pool
            .iter_mut()
            .chain(stream.pending_pool.iter_mut())
            .find(|pool| pool.generation == tag.generation);

        match event {
            pool::Event::SlotMemfd {
                slot,
                fd,
                offset,
                stride,
                size,
            } => {
                if let Some(pool) = current {
                    pool.slots.insert(
                        slot,
                        Slot {
                            fd,
                            offset,
                            stride,
                            size,
                            mapping: None,
                        },
                    );
                }
            }
            pool::Event::SlotDmabuf {
                slot, plane, fd, ..
            } => {
                if let Some(pool) = current.filter(|_| plane == 0) {
                    pool.dmabufs.insert(slot, fd);
                }
            }
            pool::Event::Done {
                fourcc,
                width,
                height,
                ..
            } => {
                if let Some(pool) = current {
                    pool.allocation = Allocation::Ready(Size { width, height }, fourcc);
                }
            }
            pool::Event::AllocFailed => {
                if let Some(pool) = current {
                    pool.allocation = Allocation::Failed;
                }
            }
            pool::Event::Damage {
                x,
                y,
                width,
                height,
            } => {
                if let Some(pool) = current {
                    pool.damage.push(Rect {
                        x,
                        y,
                        width,
                        height,
                    });
                }
            }
            pool::Event::Ready {
                slot,
                crop_x,
                crop_y,
                crop_width,
                crop_height,
                seq,
                ..
            } => {
                let Some(pool) = current else {
                    return;
                };

                let frame = Frame {
                    crop: Rect {
                        x: crop_x,
                        y: crop_y,
                        width: crop_width,
                        height: crop_height,
                    },
                    seq,
                    rects: mem::take(&mut pool.damage),
                };

                state.deliver(tag, slot, Ok(frame));
            }
            pool::Event::CaptureFailed { slot, reason } => {
                let Some(pool) = current else {
                    return;
                };

                pool.damage.clear();
                state.deliver(tag, slot, Err(u32::from(reason)));
            }
            _ => {}
        }
    }
}

ignore_registry!(Portal);

delegate_noop!(Portal: ignore WmShareSourceV1);
impl Dispatch<WmShareConsentV1, ()> for Portal {
    fn event(
        state: &mut Self,
        consent: &WmShareConsentV1,
        _: consent::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.consents.retain(|held| held != consent);
        state.events.push("consent-cancelled".to_owned());
    }
}
