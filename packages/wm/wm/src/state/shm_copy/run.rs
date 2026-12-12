//! Worker body of the copy thread.

use super::*;

/// Reads each part's rows from the pool file into its staging. A job with a row table
/// hashes the rows first and skips the copy when the diff pays: the commit then copies
/// only the changed bands when it applies. A job without parts only hashes.
pub(super) fn run(job: Job) -> Done {
    if job
        .state
        .compare_exchange(QUEUED, RUNNING, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Done {
            id: job.id,
            ran: false,
            ok: false,
            diff: None,
            pixels: None,
        };
    }

    let bytes = job
        .parts
        .iter()
        .map(|part| part.target.bytes_len())
        .sum::<usize>()
        + job.pixel_job.as_ref().map_or(0, |p| p.pixels.len());
    let _span = stilra_trace::profile::span!("shm-copy", [job.surface.into(), bytes as u64, 0, 0]);
    let mut ok = true;
    let mut found = None;

    if let Some(request) = &job.diff {
        let (rect, table) = (request.rect, &request.previous);
        found = diff::diff(
            &job.map,
            request.source,
            job.stride,
            rect,
            table,
            request.epoch,
        );
        ok = found.is_some();
    }

    let copy = found.as_ref().is_none_or(|found| found.bands.is_none());

    for mut part in job.parts {
        // Zeroes a new buffer even after a failed part, so it can be pooled.
        let rows = part.target.bytes();

        if ok && copy {
            let rows = rows
                .chunks_exact_mut(part.row)
                .map(|row| [row, Default::default(), Default::default()]);
            ok = job
                .map
                .scatter_rows(job.file.as_fd(), part.source, job.stride, part.row, rows);
        }
    }

    let pixels = job.pixel_job.map(|mut pixel_job| {
        if ok {
            let rows = pixel_job
                .pixels
                .chunks_exact_mut(pixel_job.row)
                .map(|row| [row, Default::default(), Default::default()]);
            ok = job.map.scatter_rows(
                job.file.as_fd(),
                pixel_job.source,
                job.stride,
                pixel_job.row,
                rows,
            );
        }

        pixel_job.pixels
    });

    Done {
        id: job.id,
        ran: true,
        ok,
        diff: found,
        pixels: ok.then_some(pixels).flatten(),
    }
}
