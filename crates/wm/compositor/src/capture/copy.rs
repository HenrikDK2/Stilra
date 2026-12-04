//! Copy backend: damaged rows of the composed frame into one capture target.
//!
//! Today the copy runs synchronously in row bands on the pixel pool, after the
//! frame was handed to the backend. An asynchronous backend replaces `run`
//! without touching sessions or protocol code.

use super::{damage::FrameDamage, target::Target};
use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
};

use wm_core::layout::Rect;
use wm_sys::pool::Pool;

/// Pixels per pool job; smaller bands cost more in hand-off than they save.
const MIN_PIXELS_PER_JOB: usize = 16384;

/// The composed output image the copy reads.
pub(crate) struct Source<'a> {
    pub(crate) frame: &'a [u8],
    pub(crate) stride: usize,
    pub(crate) pool: Option<&'a Pool>,
}

/// Copy every rectangle in `damage` from `source` into `target`.
pub(crate) fn run(source: &Source<'_>, damage: &[Rect], target: &Target) -> io::Result<()> {
    let rows = full_rows(source, damage, target);
    let damage = rows.as_ref().map_or(damage, FrameDamage::rects);
    target.begin()?;
    let copied = damage
        .iter()
        .try_for_each(|rect| copy_rect(source, *rect, target));
    let ended = target.end();

    copied.and(ended)
}

/// Widen damage to whole output rows when the target writes contiguous runs cheaper.
///
/// Pixels outside the damage equal what this buffer received last time, so
/// rewriting them is invisible.
fn full_rows(source: &Source<'_>, damage: &[Rect], target: &Target) -> Option<FrameDamage> {
    if !target.prefers_full_rows(source.stride) {
        return None;
    }

    let width = (source.stride / 4) as i32;
    let mut rows = FrameDamage::default();

    for rect in damage {
        rows.add(Rect::new(0, rect.y, width, rect.h));
    }

    Some(rows)
}

fn copy_rect(source: &Source<'_>, rect: Rect, target: &Target) -> io::Result<()> {
    let rows = rect.h as usize;

    let Some(pool) = source.pool else {
        return target.write_rows(source.frame, source.stride, rect, 0..rows);
    };

    // The pool itself stays on this thread; workers see only the frame and target.
    let frame = source.frame;
    let stride = source.stride;
    let failed = AtomicBool::new(false);
    let min_rows = MIN_PIXELS_PER_JOB.div_ceil(rect.w as usize).max(1);

    pool.run_rows(rows, min_rows, &|band| {
        if target.write_rows(frame, stride, rect, band).is_err() {
            failed.store(true, Ordering::Relaxed);
        }
    });

    if failed.load(Ordering::Relaxed) {
        return Err(io::Error::other("capture copy failed"));
    }

    Ok(())
}
