//! wm capture session events of one stream: topology, negotiation
//! offer, pool slots, damage and filled frames.
use super::{
    frames::ReadyFrame,
    resolve::CURSOR_METADATA,
    session::{Phase, SlotFd, Stream},
};

use wm_portal_core::capture::{CaptureEvent, WmRequest};

use std::os::fd::OwnedFd;
use stilra_pipewire::meta::Region;
use stilra_share_protocol::client::wm_share_session_v1::State;

fn clears_live_frames(state: u32) -> bool {
    state == State::Private as u32 || state == State::SourceGone as u32
}

impl Stream {
    /// End of wm's offer: the first one connects the node, later ones
    /// refresh the sizes and formats the consumer sees.
    fn offer_done(&mut self, serial: u32, requests: &mut Vec<WmRequest>) {
        self.offer.serial = Some(serial);

        if self.phase == Phase::Offering {
            self.connect(requests);
        } else {
            self.refresh_video_offer(requests);
        }
    }

    pub fn capture_event(
        &mut self,
        event: CaptureEvent,
        now_ns: u64,
        requests: &mut Vec<WmRequest>,
    ) {
        match event {
            CaptureEvent::Topology(topology) => self.located(&topology, requests),
            CaptureEvent::Constraints {
                stream_width,
                stream_height,
                max_width,
                max_height,
            } => {
                self.offer.stream = (stream_width, stream_height);
                self.offer.max = (max_width, max_height);
                self.offer.fourccs.clear();
                self.offer.modifiers.clear();
            }
            CaptureEvent::Format { fourcc } => self.offer.fourccs.push(fourcc),
            CaptureEvent::Modifier { fourcc, modifier } => {
                self.offer.modifiers.push((fourcc, modifier));
            }
            CaptureEvent::Policy { keepalive_ms, .. } => self.offer.keepalive_ms = keepalive_ms,
            CaptureEvent::Done { serial } => self.offer_done(serial, requests),
            CaptureEvent::Stopped { .. } => self.end(None, requests),
            CaptureEvent::SlotMemfd {
                slot,
                fd,
                offset,
                stride,
                size,
            } => self.slot_memfd(
                slot,
                SlotFd {
                    fd,
                    offset,
                    stride,
                    size,
                },
            ),
            CaptureEvent::PoolDone {
                fourcc,
                modifier,
                width,
                height,
            } => {
                self.pool.fourcc = fourcc;
                self.pool.modifier = (!self.pool.dmabufs.is_empty()).then_some(modifier);
                self.pool.size = (width, height);
                self.pool.complete = true;
                self.pool.request = None;
                self.offer_slots(requests);
            }
            CaptureEvent::AllocFailed => self.alloc_failed(requests),
            CaptureEvent::Damage {
                x,
                y,
                width,
                height,
            } => self.damage.add(Region {
                x: x as i32,
                y: y as i32,
                width,
                height,
            }),
            CaptureEvent::Ready {
                slot,
                crop_x,
                crop_y,
                crop_width,
                crop_height,
                pts,
                seq,
            } => {
                let crop = Region {
                    x: crop_x as i32,
                    y: crop_y as i32,
                    width: crop_width,
                    height: crop_height,
                };

                let ready = ReadyFrame {
                    slot,
                    crop,
                    pts,
                    seq,
                };

                self.frame_ready(ready, now_ns, requests);
            }
            CaptureEvent::CaptureFailed { slot, .. } => {
                self.slots.capture_failed(slot);
                self.arm(now_ns, requests);
            }
            event @ (CaptureEvent::Cursor { .. } | CaptureEvent::CursorImage { .. }) => {
                self.cursor_event(event, now_ns);
            }
            // udmabuf slots have one plane.
            CaptureEvent::SlotDmabuf {
                slot, plane: 0, fd, ..
            } => self.slot_dmabuf(slot, fd),
            CaptureEvent::State { state } if clears_live_frames(state) => {
                self.discard_live_frames(now_ns, requests);
            }
            // Extra viewer unlinking needs registry link control.
            CaptureEvent::SlotDmabuf { .. }
            | CaptureEvent::State { .. }
            | CaptureEvent::StopViewer { .. } => {}
        }
    }

    fn discard_live_frames(&mut self, now_ns: u64, requests: &mut Vec<WmRequest>) {
        if let Some(slot) = self.slots.queued() {
            self.slots.release_queued(slot);
        }

        // Stop keepalives from republishing the last desktop frame.
        self.last_published = None;
        self.last_pts = None;
        self.profile_frame = None;
        self.arm(now_ns, requests);
    }

    /// Topology known: resolve the selection and create the wm session.
    fn located(
        &mut self,
        topology: &wm_portal_core::capture::Topology,
        requests: &mut Vec<WmRequest>,
    ) {
        if self.phase != Phase::Locating {
            return;
        }

        let Some(resolved) =
            super::resolve::resolve(&self.request.selection, self.request.cursor_mode, topology)
        else {
            self.end(None, requests);
            return;
        };

        requests.push(WmRequest::CreateSession {
            key: self.key,
            source: resolved.source.clone(),
            switchable: resolved.switchable,
            cursor_mode: resolved.cursor_mode,
            size_mode: resolved.size_mode,
            stream_width: resolved.stream_size.0,
            stream_height: resolved.stream_size.1,
            app_id: self.request.app_id.clone(),
            label: self.request.app_id.clone(),
        });

        self.pointer.enabled = resolved.cursor_mode == CURSOR_METADATA;
        self.resolved = Some(resolved);
        self.phase = Phase::Offering;
        self.reset_pacer();
    }

    fn slot_memfd(&mut self, slot: u32, slot_fd: SlotFd) {
        let index = slot as usize;

        if index >= super::slots::MAX_SLOTS {
            return;
        }

        if self.pool.slots.len() <= index {
            self.pool.slots.resize_with(index + 1, || None);
        }

        self.pool.slots[index] = Some(slot_fd);
    }

    fn slot_dmabuf(&mut self, slot: u32, fd: OwnedFd) {
        let index = slot as usize;

        if index >= super::slots::MAX_SLOTS {
            return;
        }

        if self.pool.dmabufs.len() <= index {
            self.pool.dmabufs.resize_with(index + 1, || None);
        }

        self.pool.dmabufs[index] = Some(fd);
    }
}
