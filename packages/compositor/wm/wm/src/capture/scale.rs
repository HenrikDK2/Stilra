//! Box-filter downscale and solid fills into a share ring slot.
//!
//! Replaces the plain copy when a stream is smaller than its source (stream size
//! half or 1080p, fit, thumbnails). Each destination pixel averages the source
//! pixels its footprint covers. Spans are precomputed per size pair, so frames
//! only sum and write; rows run in bands on the pixel pool like `copy.rs`.

use super::target::Target;
use std::{
    io,
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

use stilra_sys::pool::Pool;
use wm_core::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

/// Pixels written per call into shared memory; a stack buffer, so frames never allocate.
const CHUNK_PIXELS: usize = 256;

/// Destination pixels per pool job, like the plain copy.
const MIN_PIXELS_PER_JOB: usize = 16384;

/// Fixed-point shift of the reciprocal used to divide channel sums.
const RECIPROCAL_SHIFT: u32 = 16;

/// Source footprint of each destination column and row for one size pair.
#[derive(Clone, Default)]
pub(crate) struct Scaler {
    source: (i32, i32),
    destination: (i32, i32),
    columns: Vec<Range<u32>>,
    rows: Vec<Range<u32>>,
}

impl Scaler {
    /// Rebuild the spans when either size changed; unchanged sizes cost one compare.
    pub(crate) fn prepare(&mut self, source: (i32, i32), destination: (i32, i32)) {
        if self.source == source && self.destination == destination {
            return;
        }

        self.source = source;
        self.destination = destination;
        fill_spans(&mut self.columns, source.0, destination.0);
        fill_spans(&mut self.rows, source.1, destination.1);
    }
}

impl Scaler {
    /// Source pixels one destination pixel reads, rounded up.
    fn footprint(&self) -> usize {
        let across = (self.source.0.max(1) as usize).div_ceil(self.destination.0.max(1) as usize);
        let down = (self.source.1.max(1) as usize).div_ceil(self.destination.1.max(1) as usize);

        across * down
    }

    /// Whether the destination is exactly half the source in both dimensions.
    fn halves(&self) -> bool {
        self.source.0 == 2 * self.destination.0 && self.source.1 == 2 * self.destination.1
    }
}

/// Footprints of `destination` cells over `source` cells, each at least one cell wide.
///
/// Refills `spans` in place: a pinned region clipped at an output edge changes
/// size every frame while dragged, and must not allocate each time.
fn fill_spans(spans: &mut Vec<Range<u32>>, source: i32, destination: i32) {
    let source = source.max(1) as u64;
    let destination = destination.max(1) as u64;

    spans.clear();
    spans.extend((0..destination).map(|cell| {
        let start = (cell * source / destination) as u32;
        let end = ((cell + 1) * source / destination) as u32;

        start..end.max(start + 1)
    }));
}

/// The composed image a scaled copy reads, already offset to the source origin.
pub(crate) struct Source<'a> {
    pub(crate) frame: &'a [u8],
    pub(crate) stride: usize,
    pub(crate) pool: Option<&'a Pool>,
}

/// Fill `rect` of the content (relative to the target offset) with box-filtered source pixels.
pub(crate) fn run(
    source: &Source<'_>,
    scaler: &Scaler,
    rect: Rect,
    target: &Target,
    target_offset: usize,
    target_stride: usize,
) -> io::Result<()> {
    // The pool stays on this thread; workers see only the frame and target.
    let frame = source.frame;
    let frame_stride = source.stride;

    let band = |rows: Range<usize>| -> io::Result<()> {
        let mut chunk = [0u8; CHUNK_PIXELS * BYTES_PER_PIXEL];

        for y in rows {
            let row = rect.y as usize + y;
            let span_rows = scaler.rows[row].clone();
            let mut x = rect.x as usize;
            let end = (rect.x + rect.w) as usize;

            while x < end {
                let count = (end - x).min(CHUNK_PIXELS);

                let pixels = &mut chunk.as_chunks_mut::<BYTES_PER_PIXEL>().0[..count];

                if scaler.halves() {
                    halve_row(frame, frame_stride, span_rows.start as usize, x, pixels);
                } else {
                    for (index, pixel) in pixels.iter_mut().enumerate() {
                        let span_columns = scaler.columns[x + index].clone();
                        *pixel = average(frame, frame_stride, span_columns, span_rows.clone());
                    }
                }

                let offset = target_offset + row * target_stride + x * BYTES_PER_PIXEL;
                target.write_at(offset, &chunk[..count * BYTES_PER_PIXEL])?;
                x += count;
            }
        }

        Ok(())
    };

    // Jobs are sized by source pixels read, so heavy thumbnail footprints still split.
    let footprint = scaler.footprint();
    in_bands(source.pool, rect, footprint, band)
}

/// Exact half size fast path: each pixel is the rounded mean of a 2x2 block.
///
/// `row` is the first of the two source rows, `x` the first destination column.
/// Plain loops over fixed-size pixels, so the compiler vectorizes them.
fn halve_row(frame: &[u8], stride: usize, row: usize, x: usize, pixels: &mut [[u8; 4]]) {
    let top_start = row * stride + x * 2 * BYTES_PER_PIXEL;
    let bottom_start = top_start + stride;
    let width = pixels.len() * 2;
    let top = frame[top_start..][..width * BYTES_PER_PIXEL]
        .as_chunks::<BYTES_PER_PIXEL>()
        .0;
    let bottom = frame[bottom_start..][..width * BYTES_PER_PIXEL]
        .as_chunks::<BYTES_PER_PIXEL>()
        .0;

    for (index, pixel) in pixels.iter_mut().enumerate() {
        let (left, right) = (2 * index, 2 * index + 1);

        for channel in 0..3 {
            let sum = u16::from(top[left][channel])
                + u16::from(top[right][channel])
                + u16::from(bottom[left][channel])
                + u16::from(bottom[right][channel]);
            pixel[channel] = ((sum + 2) >> 2) as u8;
        }

        pixel[3] = 0xFF;
    }
}

/// Mean of the source pixels in `columns` x `rows`, rounded; alpha stays opaque.
fn average(frame: &[u8], stride: usize, columns: Range<u32>, rows: Range<u32>) -> [u8; 4] {
    let mut sums = [0u32; 3];
    let first = columns.start as usize * BYTES_PER_PIXEL;
    let last = columns.end as usize * BYTES_PER_PIXEL;

    for row in rows.clone() {
        let start = row as usize * stride;

        for pixel in frame[start + first..start + last]
            .as_chunks::<BYTES_PER_PIXEL>()
            .0
        {
            sums[0] += u32::from(pixel[0]);
            sums[1] += u32::from(pixel[1]);
            sums[2] += u32::from(pixel[2]);
        }
    }

    let count = (columns.len() * rows.len()) as u32;
    let reciprocal = ((1 << RECIPROCAL_SHIFT) + count / 2) / count;
    let round = 1 << (RECIPROCAL_SHIFT - 1);

    // The rounded reciprocal can lift a full-white mean just past 255: clamp.
    let channel = |sum: u32| {
        let mean = (u64::from(sum) * u64::from(reciprocal) + round) >> RECIPROCAL_SHIFT;
        mean.min(255) as u8
    };

    [channel(sums[0]), channel(sums[1]), channel(sums[2]), 0xFF]
}

/// Fill `rect` (absolute slot pixels) with one opaque BGRx `color`.
pub(crate) fn fill(target: &Target, stride: usize, rect: Rect, color: [u8; 4]) -> io::Result<()> {
    let mut chunk = [0u8; CHUNK_PIXELS * BYTES_PER_PIXEL];

    for pixel in chunk.as_chunks_mut::<BYTES_PER_PIXEL>().0 {
        *pixel = color;
    }

    for row in rect.y..rect.y + rect.h {
        let mut x = rect.x as usize;
        let end = (rect.x + rect.w) as usize;

        while x < end {
            let count = (end - x).min(CHUNK_PIXELS);
            let offset = row as usize * stride + x * BYTES_PER_PIXEL;
            target.write_at(offset, &chunk[..count * BYTES_PER_PIXEL])?;
            x += count;
        }
    }

    Ok(())
}

/// Run `band` over the rows of `rect`, split across the pool when there is one.
fn in_bands(
    pool: Option<&Pool>,
    rect: Rect,
    footprint: usize,
    band: impl Fn(Range<usize>) -> io::Result<()> + Sync,
) -> io::Result<()> {
    let rows = rect.h as usize;

    let Some(pool) = pool else {
        return band(0..rows);
    };

    let failed = AtomicBool::new(false);
    let pixels_per_row = rect.w.max(1) as usize * footprint.max(1);
    let min_rows = MIN_PIXELS_PER_JOB.div_ceil(pixels_per_row).max(1);

    pool.run_rows(rows, min_rows, &|rows| {
        if band(rows).is_err() {
            failed.store(true, Ordering::Relaxed);
        }
    });

    if failed.load(Ordering::Relaxed) {
        return Err(io::Error::other("capture scale failed"));
    }

    Ok(())
}
