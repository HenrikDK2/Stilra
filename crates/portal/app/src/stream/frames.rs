//! Frames: metas of a filled slot, publication in graph cycles, capture
//! arming paced to the rate cap, and keepalive resends.
use super::{session::Stream, slots::Pacer};
use crate::{
    capture::{WmRequest, reason},
    pipewire::{FrameMeta, Wake},
};

use shared_pipewire::meta::Region;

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
        let filled = self.slots.filled(slot);
        let stride = self.pool_stride(slot);

        if filled && let Some(node) = &mut self.node {
            let frame = FrameMeta {
                pts_ns: pts,
                seq: u64::from(seq),
                corrupted: false,
                crop,
                damage: self.damage.rects(),
                chunk_offset: 0,
                chunk_size: stride.saturating_mul(self.pool.size.1),
                stride: stride as i32,
            };

            if node.write_frame(slot, &frame).is_err() {
                self.slots.capture_failed(slot);
            }
        }

        self.damage.clear();
        self.pacer.frame(now_ns);
        self.publish(now_ns);
        self.arm(now_ns, requests);
    }

    fn pool_stride(&self, slot: u32) -> u32 {
        self.pool
            .slots
            .get(slot as usize)
            .and_then(Option::as_ref)
            .map_or(0, |slot| slot.stride)
    }

    /// Publishes the queued frame with a driver cycle when this node
    /// drives and no cycle is in flight; a follower publishes on wake.
    fn publish(&mut self, now_ns: u64) {
        let Some(node) = &mut self.node else {
            return;
        };

        let Some(slot) = self.slots.queued() else {
            return;
        };

        if !self.running || !self.buffers_ready || self.cycle_in_flight || !node.is_driving() {
            return;
        }

        if let Ok(outcome) = node.driver_cycle(now_ns, Some(slot)) {
            self.cycle_in_flight = true;

            if outcome.published() {
                self.slots.published(slot, outcome.released());
                self.last_publish_ns = now_ns;
            }
        }
    }

    /// Keeps one capture pending in wm, paced to the rate cap.
    pub(super) fn arm(&mut self, now_ns: u64, requests: &mut Vec<WmRequest>) {
        if !self.running || !self.buffers_ready || self.slots.any_armed() {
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

    /// The Transport eventfd fired: a driver cycle ended, or another
    /// driver woke this follower.
    pub fn cycle_ready(&mut self, now_ns: u64, requests: &mut Vec<WmRequest>) {
        let Some(node) = &mut self.node else {
            return;
        };

        match node.on_cycle_wake(now_ns) {
            Ok(Wake::Completed) => {
                self.cycle_in_flight = false;
                self.publish(now_ns);
            }
            Ok(Wake::Follower) => {
                let queued = self
                    .slots
                    .queued()
                    .filter(|_| self.running && self.buffers_ready);

                if let Ok(Some(outcome)) = node.follower_cycle(now_ns, queued)
                    && let Some(slot) = queued
                    && outcome.published()
                {
                    self.slots.published(slot, outcome.released());
                    self.last_publish_ns = now_ns;
                }
            }
            Ok(Wake::Spurious) => {}
            Err(error) => {
                eprintln!("wm-portal: PipeWire cycle failed: {error}");
                self.end(Some(reason::ERROR), requests);
            }
        }

        self.arm(now_ns, requests);
    }

    /// Pacing or keepalive deadline passed.
    pub fn timer(&mut self, now_ns: u64, requests: &mut Vec<WmRequest>) {
        if self
            .keepalive_at()
            .is_some_and(|deadline| deadline <= now_ns)
        {
            self.resend(now_ns);
        }

        self.arm(now_ns, requests);
    }

    /// When the timer must fire for this stream, if at all.
    pub fn deadline(&mut self, now_ns: u64) -> Option<u64> {
        let live = self.running && self.buffers_ready;
        let pacing = (live && !self.slots.any_armed())
            .then(|| self.pacer.arm_at(now_ns))
            .flatten();

        [pacing, self.keepalive_at()].into_iter().flatten().min()
    }

    /// Policy keepalive: when the last frame goes out again if nothing
    /// new arrives. Only while driving with the frame still in the graph.
    fn keepalive_at(&self) -> Option<u64> {
        let keepalive_ns = u64::from(self.offer.keepalive_ms) * 1_000_000 / self.time_scale;
        let idle = self.running && self.buffers_ready && self.slots.queued().is_none();

        if keepalive_ns == 0 || !idle || self.last_publish_ns == 0 {
            return None;
        }

        self.slots.in_graph()?;

        Some(self.last_publish_ns.saturating_add(keepalive_ns))
    }

    /// Publishes the frame the graph holds once more.
    fn resend(&mut self, now_ns: u64) {
        let Some(node) = &mut self.node else {
            return;
        };

        let Some(slot) = self.slots.in_graph() else {
            return;
        };

        if self.cycle_in_flight || !node.is_driving() {
            return;
        }

        if let Ok(outcome) = node.driver_cycle(now_ns, Some(slot)) {
            self.cycle_in_flight = true;
            // Unpublished (consumer still reading): retry one interval on.
            self.last_publish_ns = now_ns;

            if outcome.published() {
                self.slots.published(slot, outcome.released());
            }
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
