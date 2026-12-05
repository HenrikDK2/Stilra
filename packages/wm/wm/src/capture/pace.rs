//! Share frame delivery: fill armed ring slots from the composed frame.
//!
//! Pacing is the portal's. wm fills the oldest armed slot as soon as it has
//! damage: at once when armed with damage pending, else after the next compose
//! that damages the source. One frame per stream per loop pass, no timers, and
//! static content costs nothing beyond one check per armed stream.
//!
//! The write runs on the capture worker (`jobs.rs`); `ready` follows on
//! the main thread when it finishes. A stream has at most one write running.

use super::{
    CaptureEvent, StopReason, TOKEN,
    copy::Source,
    cursor::{self, Draw, Placed},
    damage::FrameDamage,
    hdr_stream::{self, XR30},
    jobs::{Finished, Jobs, Outcome, Owner},
    slot_write::{self, Picture},
    source::Desktop,
    stream::{Placement, Stream},
    stream_cursor::{self, Mode},
    target::Target,
};

use crate::{
    handlers::share::{negotiate, protocol::wm_share_session_v1::State as Shown},
    state::PixelStorage,
    state::State,
    trace::Event,
};

use std::{os::fd::AsFd, sync::Arc};
use stilra_sys::{dmabuf, event::Poll, time::monotonic_ns};
use wm_core::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

impl State {
    /// Fill armed share slots. Runs from `flush_capture`, once the composed frame is complete.
    ///
    /// `pointer` is the pointer image on the output, for streams that show it.
    pub(crate) fn flush_streams(&mut self, pointer: Option<&Placed>) {
        if self.capture.streams.is_empty() {
            return;
        }

        self.follow_sources();
        self.sync_stream_states();

        let stride = self.w as usize * BYTES_PER_PIXEL;
        let pq = self.share_pq_pixels().cloned();
        let mut failed = Vec::new();

        for stream in &mut self.capture.streams {
            report_metadata(stream, pointer);

            let delivery = Delivery {
                frame: &self.frame,
                pq: pq.as_ref().filter(|_| stream.pq_offered),
                stride,
                pointer,
                locked: self.session_lock.locked(),
                composed_ns: self.capture.composed_ns,
                jobs: &mut self.capture.jobs,
                poll: &self.dma_poll,
            };

            match deliver(stream, delivery) {
                Ok(Some(event)) => self.trace.push(Event::Capture(event)),
                Ok(None) => {}
                Err(()) => failed.push(stream.id),
            }
        }

        for id in failed {
            self.stop_stream(id, StopReason::Error);
        }
    }

    /// Re-resolve pinned regions, which move with their toplevel.
    fn follow_sources(&mut self) {
        let desktop = Desktop {
            width: self.w,
            height: self.h,
            surfaces: &self.surfaces,
        };

        let keepalive_ms = self.share.settings.keepalive_ms;
        let readable = self.hdr_capture_available();

        for stream in &mut self.capture.streams {
            if stream.source.content().pinned() {
                let resolved = stream.source.resolve(&desktop);
                stream.update(resolved);
            }

            let pq_offered = stream.offers_pq(readable);

            let pq_changed = pq_offered != stream.pq_offered;

            if pq_changed {
                stream.pq_offered = pq_offered;

                if let Some(copy) = &mut stream.copying
                    && stream.ring.as_ref().is_some_and(|ring| ring.fourcc == XR30)
                {
                    copy.masked = true;
                }

                stream.damage_all();
            }

            // The old pool keeps working, cropped, until the portal replaces it.
            let outgrown = stream.outgrown() && !stream.renegotiated;

            if outgrown {
                stream.renegotiated = true;
            }

            if pq_changed || outgrown {
                negotiate(stream, keepalive_ms);
            }
        }
    }

    /// Send `state` where the effective state changed; the next frame shows it.
    pub(crate) fn sync_stream_states(&mut self) {
        let private = self.capture.private || self.session_lock.locked();

        for stream in &mut self.capture.streams {
            let effective = stream.effective(private);

            if effective != stream.shown {
                stream.shown = effective;
                stream.object.state(effective);
                stream.damage_all();
            }
        }
    }
}

/// The pointer image in slot pixels; none unless the stream shows live content with
/// the pointer over its source.
fn slot_pointer(
    shown: Shown,
    placement: Option<Placement>,
    pointer: Option<&Placed>,
    mode: Mode,
) -> Option<Placed> {
    if shown != Shown::Live {
        return None;
    }

    stream_cursor::in_slot(placement?, pointer?, mode)
}

/// Metadata streams: tell the portal where the pointer is, once per change.
fn report_metadata(stream: &mut Stream, pointer: Option<&Placed>) {
    if stream.cursor.mode != Mode::Metadata {
        return;
    }

    let placed = slot_pointer(stream.shown, stream.placement, pointer, Mode::Metadata);
    let crop = stream.crop();

    stream.cursor.report(&stream.object, placed.as_ref(), crop);
}

/// What one stream's delivery reads, and the worker queue it hands the write to.
struct Delivery<'a> {
    frame: &'a PixelStorage,
    pq: Option<&'a Arc<Vec<u32>>>,
    stride: usize,
    pointer: Option<&'a Placed>,
    locked: bool,
    composed_ns: u64,
    jobs: &'a mut Jobs,
    poll: &'a Poll,
}

/// A slot write running on the worker, and what `ready` reports once it lands.
pub(crate) struct StreamCopy {
    /// The lock began while this slot was being written.
    pub(super) masked: bool,
    index: usize,
    /// The slot's target; a replaced pool makes the result stale.
    target: Arc<Target>,
    /// Rectangles the write fills; pending again if it stops early.
    damage: FrameDamage,
    crop: Rect,
    composed_ns: u64,
    /// Main-thread time spent submitting the write.
    submit_ns: u64,
}

/// Start filling the stream's oldest armed slot if it has damage; returns the trace event.
fn deliver(stream: &mut Stream, delivery: Delivery<'_>) -> Result<Option<CaptureEvent>, ()> {
    if stream.copying.is_some() || stream.fence.is_some() {
        return Ok(None);
    }

    let Some(ring) = &mut stream.ring else {
        return Ok(None);
    };

    let Some(index) = ring.oldest_armed() else {
        return Ok(None);
    };

    // Embedded pointer: a move or a new image fills the slot, the sprite rectangles
    // joining its damage; the sprite itself is drawn over the copied pixels.
    let draw = (stream.cursor.mode == Mode::Embedded)
        .then(|| {
            let placed = slot_pointer(
                stream.shown,
                stream.placement,
                delivery.pointer,
                Mode::Embedded,
            );
            let content = stream.placement.map(|placement| placement.content);

            stream_cursor::clipped(placed, content?)
        })
        .flatten();
    let wanted = draw.as_ref().map(Draw::drawn);

    if stream.cursor.mode == Mode::Embedded {
        if stream.cursor.want(draw.as_ref()) {
            ring.cursor_changed();
        }

        let drawn = ring.slots[index].cursor;

        cursor::track(&mut ring.slots[index].damage, drawn, wanted);
    }

    // A slot that missed frames shown through other slots waits for real damage.
    if ring.slots[index].damage.is_empty() || !ring.has_fresh_damage() {
        let first = !std::mem::replace(&mut stream.idle_traced, true);
        let event = (first && stream.traced()).then_some(CaptureEvent::Idle { id: stream.id });
        return Ok(event);
    }

    // A consumer still reads the slot: its fence wakes the capture token, then
    // delivery retries without waiting for another compose.
    if let Some(fence) = ring.slots[index].busy() {
        delivery.poll.watch(fence.as_fd(), TOKEN).map_err(|_| ())?;
        stream.fence = Some(fence);
        let id = stream.id;
        return Ok(stream.traced().then_some(CaptureEvent::Busy { id }));
    }

    let start = monotonic_ns();
    let damage = ring.begin_write(index);
    let target = ring.slots[index].target.clone();
    let dmabuf = ring.slots[index].dmabuf.clone();
    ring.slots[index].cursor = wanted;

    let picture = Picture {
        placement: stream.placement,
        card: if delivery.locked {
            Some([0, 0, 0, 255])
        } else {
            slot_write::card(stream.shown)
        },
        scaler: stream.scaler.clone(),
        stride: ring.stride,
        cursor: draw,
    };

    let hdr = ring.fourcc == XR30;
    let pq = hdr.then(|| delivery.pq.cloned()).flatten();
    let lease = (!hdr).then(|| delivery.frame.lend());
    let frame_stride = delivery.stride;
    let protected = std::mem::take(&mut stream.protect);
    let job_target = target.clone();

    let write = move || {
        let Some(lease) = lease else {
            let frame = pq.as_deref().map(Vec::as_slice);
            return hdr_stream::write(
                &job_target,
                &damage,
                &picture,
                frame,
                frame_stride / BYTES_PER_PIXEL,
            );
        };

        let source = Source {
            frame: lease.bytes(),
            stride: frame_stride,
            pool: None,
            lease: (!protected).then_some(&lease),
        };

        // CPU access to a dma-buf slot is bracketed so the exporter keeps caches
        // coherent; the busy check above means the start does not wait.
        let Some(fd) = &dmabuf else {
            return slot_write::write(&job_target, &damage, &picture, &source);
        };

        dmabuf::sync_start(fd.as_fd(), dmabuf::Access::Write)?;
        let written = slot_write::write(&job_target, &damage, &picture, &source);
        let ended = dmabuf::sync_end(fd.as_fd(), dmabuf::Access::Write);

        written.and(ended)
    };

    delivery
        .jobs
        .spawn(delivery.poll, Owner::Stream(stream.id), write)
        .map_err(|_| ())?;

    stream.copying = Some(StreamCopy {
        masked: false,
        index,
        target,
        damage,
        crop: stream.crop(),
        composed_ns: delivery.composed_ns,
        submit_ns: monotonic_ns() - start,
    });

    Ok(None)
}

/// Finish the stream's worker write: `ready` for the slot. `Err` means the stream must stop.
pub(super) fn finish(stream: &mut Stream, done: &Finished) -> Result<Option<CaptureEvent>, ()> {
    let Some(copy) = stream.copying.take() else {
        return Ok(None);
    };

    let start = monotonic_ns();
    let index = copy.index;

    // The pool was replaced meanwhile: the new ring is fully damaged already.
    let Some(ring) = stream.ring.as_mut().filter(|ring| {
        ring.slots
            .get(index)
            .is_some_and(|slot| Arc::ptr_eq(&slot.target, &copy.target))
    }) else {
        return Ok(None);
    };

    if copy.masked && matches!(done.outcome, Outcome::Copied) {
        ring.restore(index, &copy.damage);
        ring.slots[index].cursor = None;
        return Ok(None);
    }

    match done.outcome {
        Outcome::Copied => {}
        Outcome::Revoked => {
            ring.restore(index, &copy.damage);
            ring.slots[index].cursor = None;
            stream.protect = true;
            return Ok(None);
        }
        Outcome::Failed => return Err(()),
    }

    ring.written(index);

    let pool = stream.pool.as_ref().ok_or(())?;
    let crop = copy.crop;

    for rect in copy.damage.rects() {
        pool.damage(rect.x as u32, rect.y as u32, rect.w as u32, rect.h as u32);
    }

    stream.seq = stream.seq.wrapping_add(1);
    let pts = copy.composed_ns;
    pool.ready(
        index as u32,
        crop.x as u32,
        crop.y as u32,
        crop.w as u32,
        crop.h as u32,
        (pts >> 32) as u32,
        pts as u32,
        stream.seq,
    );

    stream.idle_traced = false;

    let event = stream.traced().then_some(CaptureEvent::Frame {
        id: stream.id,
        seq: u64::from(stream.seq),
        rects: copy.damage.rects().len(),
        width: crop.w,
        height: crop.h,
        copy_ns: copy.submit_ns + (monotonic_ns() - start),
        worker_ns: done.worker_ns,
    });

    Ok(event)
}
