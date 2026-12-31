//! Frames: metas of a filled slot and capture arming paced to the rate
//! cap. Publication in graph cycles is in `cycles`.
use super::{
    session::{Buffers, Stream},
    slots::Pacer,
};

use stilra_pipewire::link::FrameMeta;
use wm_portal_core::capture::WmRequest;

use std::slice;
use stilra_pipewire::meta::Region;

impl Stream {
    /// wm filled `slot`: write its metas, queue it and publish when the
    /// graph is free.
    pub(super) fn frame_ready(
        &mut self,
        ready: ReadyFrame,
        now_ns: u64,
        requests: &mut Vec<WmRequest>,
    ) {
        let ReadyFrame {
            slot,
            crop,
            pts,
            seq,
        } = ready;

        // A newly armed slot that missed earlier frames is filled at once
        // from the compose that is already queued or published. The slot is
        // current now; the consumer gets no second copy of that picture.
        if self.last_pts == Some(pts) && self.slots.refreshed(slot) {
            self.damage.clear();
            self.arm(now_ns, requests);
            return;
        }

        self.last_pts = Some(pts);

        // wm's damage covers changes since this slot was last written, not
        // since the last delivered frame: a frame replacing an unpublished
        // one reports its whole crop.
        let replaces_queued = self.slots.queued().is_some_and(|queued| queued != slot);
        let filled = self.slots.filled(slot);
        let stride = self.pool_stride(slot);

        if filled && let Some(node) = &mut self.node {
            self.profile_frame = None;

            let damage = match replaces_queued {
                true => slice::from_ref(&crop),
                false => self.damage.rects(),
            };

            let frame = FrameMeta {
                pts_ns: pts,
                seq: u64::from(seq),
                corrupted: false,
                crop,
                damage,
                chunk_offset: 0,
                chunk_size: stride.saturating_mul(self.pool.size.1),
                stride: stride as i32,
            };

            if node.write_frame(slot, &frame).is_err() {
                self.slots.capture_failed(slot);
            } else {
                self.profile_frame =
                    stilra_app::profiling::wire_milestone("service:pipewire-buffer-ready", || {
                        [self.key, pts, u64::from(seq), u64::from(slot)]
                    })
                    .then_some((slot, seq, pts));
            }
        }

        if filled {
            self.pointer.video_frame(crop, seq);

            if self.pointer.enabled {
                self.write_pointer(slot);
            }
        }

        self.damage.clear();
        self.pacer.frame(now_ns);
        self.publish(now_ns);
        self.arm(now_ns, requests);
    }

    pub(super) fn profile_published(&mut self, slot: u32) {
        if let Some((queued, seq, pts)) = self.profile_frame.take()
            && queued == slot
        {
            stilra_app::profiling::wire_milestone("service:pipewire-published", || {
                [self.key, pts, u64::from(seq), u64::from(slot)]
            });
        }
    }

    fn pool_stride(&self, slot: u32) -> u32 {
        self.pool
            .slots
            .get(slot as usize)
            .and_then(Option::as_ref)
            .map_or(0, |slot| slot.stride)
    }

    /// Keeps one capture pending in wm, paced to the rate cap.
    pub(super) fn arm(&mut self, now_ns: u64, requests: &mut Vec<WmRequest>) {
        if !self.running || self.buffers != Buffers::Ready || self.slots.any_armed() {
            return;
        }

        if self.pacer.arm_at(now_ns).is_some() {
            return;
        }

        if let Some(slot) = self.slots.arm() {
            requests.push(WmRequest::Capture {
                key: self.key,
                slot,
            });
        }
    }

    /// Rate cap from config, option `fps` and output refresh.
    pub(super) fn reset_pacer(&mut self) {
        let Some(resolved) = &self.resolved else {
            return;
        };

        let config_cap = (self.max_fps > 0).then_some(self.max_fps);
        let cap = [
            Some(resolved.refresh_hz),
            resolved.fps,
            config_cap,
            self.consumer_fps,
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(resolved.refresh_hz);

        self.pacer = Pacer::new(cap, resolved.refresh_hz);
        self.set_pointer_cap(cap);
    }
}

/// A filled slot as wm's `ready` reports it.
pub(super) struct ReadyFrame {
    pub slot: u32,
    /// Content rectangle in buffer pixels.
    pub crop: Region,
    pub pts: u64,
    pub seq: u32,
}
