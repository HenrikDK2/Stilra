//! Worker body of the copy thread.

use super::*;

/// Reads each part's rows from the pool file into its staging. A job with a row table
/// hashes the rows first and skips the copy when the diff pays: the commit then copies
/// only the changed bands when it applies. A job without parts only hashes.
pub fn run<C: CopyPool>(mut job: Job<C>) -> Done {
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
        .map(|part| C::target_len(&part.target))
        .sum::<usize>()
        + job.pixel_job.as_ref().map_or(0, |p| p.pixels.len());
    let _span = stilra_trace::profile::span!("shm-copy", [job.surface.into(), bytes as u64, 0, 0]);
    let mut ok = match job.map.recovery_mapping(&*job.file) {
        Ok(Some(map)) => {
            job.map = Arc::new(map);
            true
        }
        Ok(None) => true,
        Err(_) => false,
    };
    let mut found = None;

    if ok && let Some(request) = &mut job.diff {
        let (rect, table) = (request.rect, &request.previous);
        let mut spare = std::mem::take(&mut request.spare);
        found = rows::diff_with_abort(rows::DiffParams {
            spare: &mut spare,
            map: &job.map,
            source: request.source,
            stride: job.stride,
            rect,
            previous: table,
            previous_arc: Some(table),
            epoch: request.epoch,
            allow_abort: request.allow_abort,
        });
        ok = found.is_some();

        if let Some(found) = &mut found {
            found.lend_back(spare);
        }
    }

    let copy = found.as_ref().is_none_or(|found| found.bands.is_none());

    for mut part in job.parts {
        // Zeroes a new buffer even after a failed part, so it can be pooled.
        let rows = C::target_bytes(&mut part.target);

        if ok && copy {
            ok = packed::copy_mapping(&job.map, &job.file, part.source, job.stride, part.row, rows);
        }
    }

    let pixels = job.pixel_job.map(|mut pixel_job| {
        if ok {
            ok = packed::copy_mapping(
                &job.map,
                &job.file,
                pixel_job.source,
                job.stride,
                pixel_job.row,
                &mut pixel_job.pixels,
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
