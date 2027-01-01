//! Share worker writes and completion for one armed slot.

use super::{Delivery, StreamCopy, complete, picture};
use crate::{
    CaptureEvent, Failed, XR30, cursor,
    stream::{Placement, Purpose, Stream},
};
use std::{io, os::fd::AsFd};
use stilra_protocols::server::share::wm_share_session_v1::State as Shown;
use wm_capture::{
    copy::Source,
    cursor::{Draw, Placed},
    damage::FrameDamage,
    jobs::{Outcome, TOKEN},
    stream_cursor::{self, Mode},
    target::Target,
};

use stilra_sys::{memory::PixelLease, time::monotonic_ns};
use wm_capture::slot::{self, Picture, StreamWrite, covered};
use wm_core_api::layout::Rect;

/// Bound the bytes and row writes performed on the compositor per dispatch.
pub const INLINE_BYTES: usize = 4096;

pub fn embedded_cursor(
    mode: Mode,
    shown: Shown,
    placement: Option<Placement>,
    bounds: Rect,
    pointer: Option<&Placed>,
) -> Option<Draw> {
    if mode != Mode::Embedded {
        return None;
    }

    let placed = slot_pointer(shown, placement, pointer, Mode::Embedded);
    stream_cursor::clipped(placed, placement?.content.clip(bounds))
}
/// Start filling the stream's oldest armed slot if it has damage; returns the trace event.
#[inline]
pub fn deliver(
    stream: &mut Stream,
    delivery: Delivery<'_>,
    inline_bytes: &mut usize,
    trace: &wm_trace_model::Trace,
) -> Result<Option<CaptureEvent>, Failed> {
    if stream.copying.is_some() || stream.fence.is_some() {
        return Ok(None);
    }

    let placement = stream.placement;
    let Some(ring) = &mut stream.ring else {
        return Ok(None);
    };

    let Some(index) = ring.oldest_armed() else {
        return Ok(None);
    };

    let bounds = ring.bounds();

    // Embedded pointer: a move or a new image fills the slot, the sprite rectangles
    // joining its damage; the sprite itself is drawn over the copied pixels.
    let draw = embedded_cursor(
        stream.cursor.mode,
        stream.shown,
        placement,
        bounds,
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
        delivery
            .poll
            .watch(fence.as_fd(), TOKEN)
            .map_err(|_| Failed)?;
        stream.fence = Some(fence);
        let id = stream.id;
        return Ok(stream.traced().then_some(CaptureEvent::Busy { id }));
    }

    let start = (stream.purpose == Purpose::Stream
        && (trace.enabled() || stilra_trace::profile::enabled()))
    .then(monotonic_ns);
    let mut damage = ring.begin_write(index);
    let target = ring.slots[index].target.clone();
    let dmabuf = ring.slots[index].dmabuf.clone();
    ring.slots[index].cursor = wanted;
    let stride = ring.stride;
    let hdr = ring.fourcc == XR30;

    let picture = picture(stream, &delivery, bounds, stride, draw);
    if let Some(placement) = placement {
        covered::expand_damage(&mut damage, placement.content, bounds, &picture.covered);
    }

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
        write_inline(&delivery, &target, &damage, &picture).map_err(|_| Failed)?;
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
        .map_err(|_| Failed)?;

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

    slot::write_sdr(target, damage, picture, &source, None)
}

/// The pointer image in slot pixels; none unless the stream shows live content with
/// the pointer over its source.
#[inline]
pub fn slot_pointer(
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
