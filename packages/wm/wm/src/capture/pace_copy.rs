//! Share worker writes and completion for one armed slot.

use super::slot_pointer;
use crate::capture::{
    CaptureEvent, TOKEN,
    copy::Source,
    cursor::{self, Draw, Placed},
    damage::FrameDamage,
    hdr_stream::{self, XR30},
    jobs::{Finished, Jobs, Outcome},
    slot_write::{self, Picture},
    stream::{Placement, Purpose, Stream},
    stream_cursor::{self, Mode},
    target::Target,
};

use crate::handlers::share::protocol::wm_share_session_v1::State as Shown;
use crate::state::PixelStorage;
use std::{
    io,
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
};

use stilra_sys::{event::Poll, memory::PixelLease, time::monotonic_ns};
use wm_core::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

/// Bound the bytes and row writes performed on the compositor per dispatch.
pub(super) const INLINE_BYTES: usize = 4096;

fn embedded_cursor(
    mode: Mode,
    shown: Shown,
    placement: Option<Placement>,
    pointer: Option<&Placed>,
) -> Option<Draw> {
    if mode != Mode::Embedded {
        return None;
    }

    let placed = slot_pointer(shown, placement, pointer, Mode::Embedded);
    stream_cursor::clipped(placed, placement?.content)
}

/// What one stream's delivery reads, and the worker queue it hands the write to.
pub(super) struct Delivery<'a> {
    pub(super) frame: &'a PixelStorage,
    pub(super) window_pixels: Option<PixelLease>,
    pub(super) offset: usize,
    pub(super) pq: Option<&'a Arc<Vec<u32>>>,
    pub(super) stride: usize,
    pub(super) pointer: Option<&'a Placed>,
    pub(super) locked: bool,
    pub(super) mask: [u8; 4],
    pub(super) exclusion: Option<wm_core::config::ExcludeMode>,
    pub(super) composed_ns: u64,
    pub(super) jobs: &'a mut Jobs,
    pub(super) poll: &'a Poll,
}

/// A slot write running on the worker, and what `ready` reports once it lands.
pub(crate) struct StreamCopy {
    /// State or source changed while this slot was being written; discard its completion.
    pub(in crate::capture) masked: bool,
    pub(in crate::capture) live: bool,
    index: usize,
    /// The slot's target; a replaced pool makes the result stale.
    target: Arc<Target>,
    /// Rectangles the write fills; pending again if it stops early.
    damage: FrameDamage,
    crop: Rect,
    composed_ns: u64,
    /// Main-thread time spent submitting the write.
    submit_ns: Option<u64>,
}

/// Owned source and destination for a portal slot write on the capture worker.
pub(in crate::capture) struct StreamWrite {
    lease: Option<PixelLease>,
    pq: Option<Arc<Vec<u32>>>,
    target: Arc<Target>,
    damage: FrameDamage,
    picture: Picture,
    dmabuf: Option<Arc<OwnedFd>>,
    stride: usize,
    offset: usize,
    protected: bool,
    pub(in crate::capture) trace: bool,
}

impl StreamWrite {
    pub(in crate::capture) fn run(self) -> io::Result<()> {
        let Some(lease) = self.lease else {
            let frame = self.pq.as_deref().map(Vec::as_slice);
            return hdr_stream::write(
                &self.target,
                &self.damage,
                &self.picture,
                frame,
                self.stride / BYTES_PER_PIXEL,
            );
        };

        let source = Source {
            frame: &lease.bytes()[self.offset..],
            stride: self.stride,
            pool: None,
            lease: (!self.protected).then_some(&lease),
        };

        slot_write::write_sdr(
            &self.target,
            &self.damage,
            &self.picture,
            &source,
            self.dmabuf.as_deref(),
        )
    }
}

/// Start filling the stream's oldest armed slot if it has damage; returns the trace event.
pub(super) fn deliver(
    stream: &mut Stream,
    delivery: Delivery<'_>,
    inline_bytes: &mut usize,
    trace: &crate::trace::Trace,
) -> Result<Option<CaptureEvent>, ()> {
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
    let draw = embedded_cursor(
        stream.cursor.mode,
        stream.shown,
        stream.placement,
        delivery.pointer,
    );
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

    let start = (stream.purpose == Purpose::Stream
        && (trace.enabled() || stilra_trace::profile::enabled()))
    .then(monotonic_ns);
    let damage = ring.begin_write(index);
    let target = ring.slots[index].target.clone();
    let dmabuf = ring.slots[index].dmabuf.clone();
    ring.slots[index].cursor = wanted;

    let picture = Picture {
        placement: stream.placement,
        bounds: ring.bounds(),
        card: if delivery.locked {
            Some([0, 0, 0, 255])
        } else {
            slot_write::card(stream.shown).or_else(|| {
                (delivery.exclusion == Some(wm_core::config::ExcludeMode::Mask))
                    .then_some(delivery.mask)
            })
        },
        scaler: stream.scaler.clone(),
        blur: delivery.exclusion == Some(wm_core::config::ExcludeMode::Blur),
        stride: ring.stride,
        cursor: draw,
    };

    let hdr = ring.fourcc == XR30;
    let mut copy = StreamCopy {
        masked: false,
        live: stream.shown == Shown::Live,
        index,
        target: target.clone(),
        damage,
        crop: stream.crop(),
        composed_ns: delivery.composed_ns,
        submit_ns: None,
    };

    if !hdr && dmabuf.is_none() && picture.reserve_inline(&damage, inline_bytes) {
        write_inline(&delivery, &target, &damage, &picture).map_err(|_| ())?;
        stream.protect = false;
        copy.submit_ns = start.map(|start| monotonic_ns() - start);
        return complete(stream, copy, Outcome::Copied, 0);
    }

    let pq = hdr.then(|| delivery.pq.cloned()).flatten();
    let lease = (!hdr).then(|| {
        delivery
            .window_pixels
            .unwrap_or_else(|| delivery.frame.lend())
    });
    let write = StreamWrite {
        lease,
        pq,
        target,
        damage,
        picture,
        dmabuf,
        stride: delivery.stride,
        offset: delivery.offset,
        protected: std::mem::take(&mut stream.protect),
        trace: start.is_some(),
    };

    delivery
        .jobs
        .write_stream(delivery.poll, stream.id, write)
        .map_err(|_| ())?;

    copy.submit_ns = start.map(|start| monotonic_ns() - start);
    stream.copying = Some(copy);

    Ok(None)
}

fn write_inline(
    delivery: &Delivery<'_>,
    target: &Target,
    damage: &FrameDamage,
    picture: &Picture,
) -> io::Result<()> {
    let pixels = delivery
        .window_pixels
        .as_ref()
        .map_or(&**delivery.frame, PixelLease::bytes);
    let source = Source {
        frame: &pixels[delivery.offset..],
        stride: delivery.stride,
        pool: None,
        lease: None,
    };

    slot_write::write_sdr(target, damage, picture, &source, None)
}

/// Finish the stream's worker write: `ready` for the slot. `Err` means the stream must stop.
pub(in crate::capture) fn finish(
    stream: &mut Stream,
    done: &Finished,
) -> Result<Option<CaptureEvent>, ()> {
    let Some(copy) = stream.copying.take() else {
        return Ok(None);
    };

    complete(stream, copy, done.outcome, done.worker_ns)
}

fn complete(
    stream: &mut Stream,
    copy: StreamCopy,
    outcome: Outcome,
    worker_ns: u64,
) -> Result<Option<CaptureEvent>, ()> {
    let start = copy.submit_ns.map(|_| monotonic_ns());
    let index = copy.index;

    // The pool was replaced meanwhile: the new ring is fully damaged already.
    let Some(ring) = stream.ring.as_mut().filter(|ring| {
        ring.slots
            .get(index)
            .is_some_and(|slot| Arc::ptr_eq(&slot.target, &copy.target))
    }) else {
        return Ok(None);
    };

    if copy.masked && matches!(outcome, Outcome::Copied) {
        ring.restore(index, &copy.damage);
        ring.slots[index].cursor = None;
        return Ok(None);
    }

    match outcome {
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

    crate::capture::trace::profile_ready(stream, pts);

    let event = start
        .zip(copy.submit_ns)
        .map(|(start, submit_ns)| CaptureEvent::Frame {
            id: stream.id,
            seq: u64::from(stream.seq),
            rects: copy.damage.rects().len(),
            width: crop.w,
            height: crop.h,
            copy_ns: submit_ns + (monotonic_ns() - start),
            worker_ns,
        });

    Ok(event)
}
