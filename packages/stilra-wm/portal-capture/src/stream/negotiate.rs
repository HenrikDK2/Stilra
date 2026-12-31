//! Stream negotiation: the client node sized to wm's offer, and the
//! wm pool behind PipeWire's buffers.
use super::{
    session::{Buffers, Phase, PoolRequest, Stream, VideoOffer},
    slots::{MAX_SLOTS, Slots},
};

use stilra_log::StallGuard;
use stilra_pipewire::link::{NodeLink, PlaneFd, SlotPlanes};
use wm_portal_core::capture::{WmRequest, memory, reason};

use stilra_pipewire::{
    node::{BufferRequest, Config, VideoFormat},
    pod::Rectangle,
};

use std::os::fd::AsFd;

/// Least slots a wm pool may have.
const MIN_POOL_SLOTS: u32 = 2;

const CLIENT_PROPS: [(&str, &str); 1] = [("application.name", "wm-portal")];

impl Stream {
    /// wm offered sizes and formats: connect the client node.
    pub(super) fn connect(&mut self, requests: &mut Vec<WmRequest>) {
        let (Some(path), Some(resolved)) = (&self.socket_path, &self.resolved) else {
            return self.end(Some(reason::ERROR), requests);
        };

        let offered = self.video_offer();
        let node_name = format!("wm-share-{}", self.key);
        let description = format!("wm: {}", self.request.selection.source.label());
        let config = Config::video(&node_name, rectangle(offered.stream), resolved.refresh_hz)
            .identity(&description, &CLIENT_PROPS)
            .buffers(rectangle(offered.max), &offered.formats, &offered.modifiers)
            .cursor_metadata(self.pointer.enabled);

        let _stall = StallGuard::start("portal", "PipeWire connect", 16);
        let connected =
            stilra_app::profiling::stage("service:pipewire-connect", [self.key, 0, 0], || {
                NodeLink::connect(path, &config)
            });

        match connected {
            Ok(node) => {
                self.node = Some(node);
                self.advertised = offered;
                self.phase = Phase::Binding;
            }
            Err(error) => {
                stilra_log::warn!("app", "wm-portal: PipeWire connect failed: {error}");
                self.end(Some(reason::ERROR), requests);
            }
        }
    }

    /// Converts the compositor's capture constraints into a PipeWire offer.
    fn video_offer(&self) -> VideoOffer {
        let formats = self
            .offer
            .fourccs
            .iter()
            .filter_map(|fourcc| format_of(*fourcc))
            .collect();

        let mut modifiers: Vec<u64> = Vec::new();

        for (fourcc, modifier) in &self.offer.modifiers {
            // perf-ok: security-sensitive path
            if self.offer.fourccs.contains(fourcc) && !modifiers.contains(modifier) {
                modifiers.push(*modifier);
            }
        }

        VideoOffer {
            stream: self.offer.stream,
            max: self.offer.max,
            formats,
            modifiers,
        }
    }

    /// Re-advertise changed sizes, formats or modifiers to connected consumers.
    pub(super) fn refresh_video_offer(&mut self, requests: &mut Vec<WmRequest>) {
        let offered = self.video_offer();

        if offered == self.advertised {
            return;
        }

        let Some(node) = &mut self.node else {
            return;
        };

        if let Err(error) = node.set_video_offer(
            rectangle(offered.stream),
            rectangle(offered.max),
            &offered.formats,
            &offered.modifiers,
        ) {
            stilra_log::warn!("app", "wm-portal: video offer refresh failed: {error:?}");
            return self.end(Some(reason::ERROR), requests);
        }

        self.advertised = offered;
        self.drain_node(requests);
    }

    /// PipeWire wants buffers: reuse the wm pool when it fits, else ask
    /// wm for a new one.
    pub(super) fn allocate(&mut self, request: BufferRequest, requests: &mut Vec<WmRequest>) {
        let Some(format) = self.node.as_ref().and_then(|node| node.negotiated_format()) else {
            return;
        };

        self.buffers = Buffers::Wanted;

        let fourcc = format.format.drm_fourcc();
        let modifier = format.modifier;
        let slots = request.n_buffers.clamp(MIN_POOL_SLOTS, MAX_SLOTS as u32);

        // Every pool has memfds; a DmaBuf stream also needs a dma-buf per slot.
        let has_memory = modifier.is_none()
            || (self.pool.modifier == modifier
                && self.pool.dmabufs.len() == slots as usize
                && self.pool.dmabufs.iter().all(Option::is_some));

        let fits = self.pool.complete
            && self.pool.fourcc == fourcc
            && has_memory
            && self.pool.slots.len() == slots as usize
            && self.pool.slots.iter().flatten().all(|slot| {
                slot.stride >= request.stride
                    && slot.size.saturating_sub(slot.offset) >= request.size
            });

        if fits {
            return self.offer_slots(requests);
        }

        let Some(serial) = self.offer.serial else {
            return self.end(Some(reason::ERROR), requests);
        };

        // The old pool's pending captures go with it.
        self.pool = Default::default();
        self.slots = Slots::new(0);

        let asked = PoolRequest {
            serial,
            slots,
            fourcc,
            modifier,
        };

        self.request_pool(asked, requests);
    }

    /// Asks wm for a pool sized to the offer's maximum.
    fn request_pool(&mut self, asked: PoolRequest, requests: &mut Vec<WmRequest>) {
        self.pool.request = Some(asked);

        // DmaBuf pools keep the memfds too: wm writes through them.
        let (modifiers, memory) = match asked.modifier {
            Some(modifier) => (vec![modifier], memory::MEMFD | memory::DMABUF),
            None => (Vec::new(), memory::MEMFD),
        };

        requests.push(WmRequest::BufferPool {
            key: self.key,
            serial: asked.serial,
            slots: asked.slots,
            fourcc: asked.fourcc,
            modifiers,
            memory,
            max_width: self.offer.max.0,
            max_height: self.offer.max.1,
        });
    }

    /// wm refused the pool. wm renegotiated after the request (a newer
    /// `done` serial) and refuses the stale serial: ask again with the
    /// new one while it still offers the format. A DmaBuf pool wm cannot
    /// allocate drops that modifier, so the consumer falls back to MemFd.
    /// Anything else ends the stream.
    pub(super) fn alloc_failed(&mut self, requests: &mut Vec<WmRequest>) {
        let asked = self.pool.request.take();
        let fourcc_offered = |asked: &PoolRequest| self.offer.fourccs.contains(&asked.fourcc);

        match (asked.filter(fourcc_offered), self.offer.serial) {
            (Some(asked), Some(serial)) if serial != asked.serial => {
                self.request_pool(PoolRequest { serial, ..asked }, requests);
            }
            (Some(asked), _) if asked.modifier.is_some() => self.modifier_failed(requests),
            _ => self.end(Some(reason::ERROR), requests),
        }
    }

    /// Re-announce the formats without the failed modifier.
    fn modifier_failed(&mut self, requests: &mut Vec<WmRequest>) {
        let Some(node) = &mut self.node else {
            return;
        };

        self.buffers = Buffers::Cleared;

        if let Err(error) = node.modifier_failed() {
            stilra_log::warn!("app", "wm-portal: DmaBuf fallback failed: {error:?}");
            return self.end(Some(reason::ERROR), requests);
        }

        self.drain_node(requests);
    }

    /// Hands the complete wm pool to PipeWire, slot index = buffer id,
    /// while PipeWire still wants buffers.
    pub(super) fn offer_slots(&mut self, requests: &mut Vec<WmRequest>) {
        let Some(node) = &mut self.node else {
            return;
        };

        if self.buffers != Buffers::Wanted {
            return;
        }

        let dmabuf = node
            .negotiated_format()
            .is_some_and(|format| format.modifier.is_some());

        // A DmaBuf stream hands out the udmabuf over the same pages as the memfd.
        let planes: Option<Vec<[PlaneFd<'_>; 1]>> = self
            .pool
            .slots
            .iter()
            .enumerate()
            .map(|(index, slot)| {
                let slot = slot.as_ref()?;

                let fd = if dmabuf {
                    self.pool.dmabufs.get(index)?.as_ref()?.as_fd()
                } else {
                    slot.fd.as_fd()
                };

                let plane = PlaneFd {
                    fd,
                    offset: slot.offset,
                    size: slot.size.saturating_sub(slot.offset),
                };

                Some([plane])
            })
            .collect();

        let Some(planes) = planes else {
            return self.end(Some(reason::ERROR), requests);
        };

        let slots: Vec<SlotPlanes<'_>> =
            planes.iter().map(|planes| SlotPlanes { planes }).collect();

        self.buffers = Buffers::Cleared;

        if let Err(error) = node.provide_buffers(&slots) {
            stilra_log::warn!("app", "wm-portal: PipeWire buffers refused: {error:?}");
            return self.end(Some(reason::ERROR), requests);
        }

        self.drain_node(requests);
    }

    /// Handle events that node commands raised (BuffersReady, FormatCleared).
    fn drain_node(&mut self, requests: &mut Vec<WmRequest>) {
        let Some(node) = &mut self.node else {
            return;
        };

        let mut events = Vec::new();
        let drained = node.take_events(&mut events);

        for event in events {
            self.node_event(event, stilra_sys::time::monotonic_ns(), requests);
        }

        if drained.is_err() {
            self.end(Some(reason::ERROR), requests);
        }
    }
}

/// PipeWire format of a wm MemFd fourcc.
fn format_of(fourcc: u32) -> Option<VideoFormat> {
    [
        VideoFormat::Bgrx,
        VideoFormat::Bgra,
        VideoFormat::Xrgb2101010Pq,
    ]
    .into_iter()
    .find(|format| format.drm_fourcc() == fourcc)
}

fn rectangle((width, height): (u32, u32)) -> Rectangle {
    Rectangle { width, height }
}
