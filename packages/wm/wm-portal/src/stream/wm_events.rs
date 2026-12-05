//! wm capture session events of one stream: topology, negotiation
//! offer, pool slots, damage and filled frames.
use super::{
    frames::ReadyFrame,
    session::{Phase, SlotFd, Stream},
};

use crate::capture::{CaptureEvent, WmRequest};

use stilra_pipewire::meta::Region;

impl Stream {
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
            }
            CaptureEvent::Format { fourcc } => self.offer.fourccs.push(fourcc),
            CaptureEvent::Policy { keepalive_ms, .. } => self.offer.keepalive_ms = keepalive_ms,
            CaptureEvent::Done { serial } => {
                self.offer.serial = Some(serial);

                if self.phase == Phase::Offering {
                    self.connect(requests);
                }
            }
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
                width,
                height,
                ..
            } => {
                self.pool.fourcc = fourcc;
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
            // Dmabuf (S13), card states (frames show them) and extra
            // viewer unlinking (no link control without a registry).
            CaptureEvent::SlotDmabuf { .. }
            | CaptureEvent::Modifier { .. }
            | CaptureEvent::State { .. }
            | CaptureEvent::StopViewer { .. } => {}
        }
    }

    /// Topology known: resolve the selection and create the wm session.
    fn located(&mut self, topology: &crate::capture::Topology, requests: &mut Vec<WmRequest>) {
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
}
