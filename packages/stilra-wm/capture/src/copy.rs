//! Copy backend: damaged rows of the composed frame into one capture target.
//!
//! Output captures and share streams run these copies on the capture worker
//! (`jobs.rs`) over a lease of the frame, window copies over a lease of their
//! source; excluded-content copies still run here on the main thread, in row
//! bands on the pixel pool.

use crate::{overlay::Overlay, target::Target};
use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
};

use stilra_sys::memory::PixelLease;
use stilra_sys_dmabuf::pool::Pool;
use wm_core_api::layout::Rect;

/// Pixels per pool job, and per revocation check on the worker; smaller bands
/// cost more in hand-off than they save.
const MIN_PIXELS_PER_JOB: usize = 16384;

/// The composed output image the copy reads.
pub struct Source<'a> {
    pub frame: &'a [u8],
    pub stride: usize,
    pub pool: Option<&'a Pool>,
    /// The frame lease of a worker copy: the copy stops between bands once
    /// the main thread wants the frame back.
    pub lease: Option<&'a PixelLease>,
}

/// The copy stopped because the main thread reclaimed the frame.
pub fn revoked() -> io::Error {
    io::Error::from(io::ErrorKind::Interrupted)
}

/// Copy every rectangle in `damage` from `source` into `target`.
///
/// `shift` bytes are added to every target offset; it places the copy inside
/// the buffer (a stream's content origin).
pub fn run(source: &Source<'_>, damage: &[Rect], target: &Target, shift: usize) -> io::Result<()> {
    damage
        .iter()
        .try_for_each(|rect| copy_rect(source, *rect, target, shift))
}

/// [`run`] with CPU access open, then let `finish` draw over the copy
/// (exclusions, cursor). A shrinkable shm target is written under a fault guard.
pub fn run_then(
    source: &Source<'_>,
    damage: &[Rect],
    target: &Target,
    finish: impl FnOnce(&Target) -> io::Result<()>,
) -> io::Result<()> {
    target.begin()?;
    let copied = target.guarded(|| run(source, damage, target, 0).and_then(|()| finish(target)));
    let ended = target.end();

    copied.and(ended)
}

/// [`run_then`] for a copy drawing excluded content: only damage outside the
/// overlay's pieces is copied, then `overlay` writes the pieces (underlay, mask
/// or frost sampled from its source frame) before `finish` draws.
///
/// The client may read its shared buffer at any time, so excluded pixels
/// never enter it, even when the overlay pass fails partway.
pub fn run_redacted(
    source: &Source<'_>,
    damage: &[Rect],
    overlay: &Overlay<'_>,
    target: &Target,
    finish: impl FnOnce(&Target) -> io::Result<()>,
) -> io::Result<()> {
    let uncovered = overlay.uncovered(damage);

    run_then(source, &uncovered, target, |target| {
        overlay.apply(target, damage)?;
        finish(target)
    })
}

fn copy_rect(source: &Source<'_>, rect: Rect, target: &Target, shift: usize) -> io::Result<()> {
    let rows = rect.h as usize;
    let min_rows = MIN_PIXELS_PER_JOB.div_ceil(rect.w as usize).max(1);

    let Some(pool) = source.pool else {
        return copy_bands(source, rect, target, shift, min_rows);
    };

    // The pool itself stays on this thread; workers see only the frame and target.
    let frame = source.frame;
    let stride = source.stride;
    let failed = AtomicBool::new(false);

    pool.run_rows(rows, min_rows, &|band| {
        if target.write_rows(frame, stride, rect, band, shift).is_err() {
            failed.store(true, Ordering::Relaxed);
        }
    });

    if failed.load(Ordering::Relaxed) {
        return Err(io::Error::other("capture copy failed"));
    }

    Ok(())
}

/// Copy `rect` on this thread in bands of `band_rows`, checking the lease between bands.
fn copy_bands(
    source: &Source<'_>,
    rect: Rect,
    target: &Target,
    shift: usize,
    band_rows: usize,
) -> io::Result<()> {
    let rows = rect.h as usize;

    let Some(lease) = source.lease else {
        return target.write_rows(source.frame, source.stride, rect, 0..rows, shift);
    };

    for start in (0..rows).step_by(band_rows) {
        if lease.revoked() {
            return Err(revoked());
        }

        let band = start..(start + band_rows).min(rows);
        target.write_rows(source.frame, source.stride, rect, band, shift)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests;
