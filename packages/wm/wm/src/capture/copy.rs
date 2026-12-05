//! Copy backend: damaged rows of the composed frame into one capture target.
//!
//! Today the copy runs synchronously in row bands on the pixel pool, after the
//! frame was handed to the backend. An asynchronous backend replaces `run`
//! without touching sessions or protocol code.

use super::target::Target;
use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
};

use stilra_sys::pool::Pool;
use wm_core::layout::Rect;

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
    run_then(source, damage, target, |_| Ok(()))
}

/// [`run`], then let `finish` draw over the copy (exclusions, cursor) while
/// CPU access is open.
pub(crate) fn run_then(
    source: &Source<'_>,
    damage: &[Rect],
    target: &Target,
    finish: impl FnOnce(&Target) -> io::Result<()>,
) -> io::Result<()> {
    target.begin()?;
    let copied = damage
        .iter()
        .try_for_each(|rect| copy_rect(source, *rect, target))
        .and_then(|()| finish(target));
    let ended = target.end();

    copied.and(ended)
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
