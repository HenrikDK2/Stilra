//! Completion and Wayland `ready` delivery for an armed share stream slot write.

use super::StreamCopy;
use crate::capture::{
    CaptureEvent,
    jobs::{Finished, Outcome},
    stream::Stream,
};
use std::sync::Arc;
use stilra_sys::time::monotonic_ns;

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

pub(super) fn complete(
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
