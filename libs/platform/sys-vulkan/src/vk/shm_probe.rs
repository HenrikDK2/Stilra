//! Startup check that this device copies from a udmabuf-backed transfer source.
//!
//! Driver support for foreign dma-bufs as buffer memory cannot be read from a
//! capability bit alone, so the wm copies a known pattern from a udmabuf into a
//! texture once per device and compares the readback. Any failure names its step
//! and the caller keeps copying shm commits on the CPU.
use super::canvas::{Area, Canvas};
use std::io::{Error, Result};
use std::os::fd::AsFd;
use std::os::unix::fs::FileExt;
use stilra_sys::memory::{anonymous_file_named, seal_size};
use stilra_sys_dmabuf::dmabuf::Udmabuf;

const WIDTH: u32 = 64;
const HEIGHT: u32 = 64;
/// Wider than the image and not a multiple of 256: the layout of most toolkits.
const STRIDE: usize = 272;
/// The pattern starts inside its first page, like buffers packed into a pool.
const OFFSET: u64 = 64;
const ID: u32 = 1;

/// A failed probe step.
#[derive(Debug)]
pub struct ProbeFailure {
    /// `memfd`, `udmabuf`, `import`, `copy`, `readback` or `compare`.
    pub step: &'static str,
    pub error: Error,
}

impl std::fmt::Display for ProbeFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.step, self.error)
    }
}

fn step<T>(step: &'static str, result: Result<T>) -> std::result::Result<T, ProbeFailure> {
    result.map_err(|error| ProbeFailure { step, error })
}

fn pattern(x: usize, y: usize) -> [u8; 4] {
    [x as u8, y as u8, (x ^ y) as u8 | 1, (x + 3 * y) as u8]
}

impl Canvas {
    /// Copies a pattern from a fresh udmabuf into a texture of a scratch canvas on
    /// this canvas's device and compares the readback.
    pub fn probe_shm_source(&self, device: &Udmabuf) -> std::result::Result<(), ProbeFailure> {
        let row = WIDTH as usize * 4;
        let span = STRIDE * (HEIGHT as usize - 1) + row;

        let range = step(
            "memfd",
            (|| {
                let pool = anonymous_file_named(c"stilra:shm-probe")?;
                pool.set_len((OFFSET + span as u64).next_multiple_of(4096))?;

                let mut line = Vec::with_capacity(row);

                for y in 0..HEIGHT as usize {
                    line.clear();
                    line.extend((0..WIDTH as usize).flat_map(|x| pattern(x, y)));
                    pool.write_all_at(&line, OFFSET + (y * STRIDE) as u64)?;
                }

                seal_size(&pool)?;
                Ok(pool)
            })(),
        )
        .and_then(|pool| {
            step(
                "udmabuf",
                stilra_sys_dmabuf::shm_dmabuf::wrap(device, pool.as_fd(), OFFSET, span as u64),
            )
        })?;

        let mut scratch = step(
            "import",
            Canvas::new(self.target.graphics.clone(), WIDTH, HEIGHT),
        )?;
        let source = step(
            "import",
            scratch.import_shm_source(range.dmabuf.as_fd(), range.len),
        )?;

        step(
            "copy",
            (|| {
                let mut uploads = scratch.uploads()?;
                uploads.texture(ID, WIDTH, HEIGHT, true)?;

                let full = Area {
                    x: 0,
                    y: 0,
                    width: WIDTH,
                    height: HEIGHT,
                };

                if !uploads.write_shm(ID, full, &source, range.offset as usize, STRIDE)? {
                    return Err(Error::other("layout refused"));
                }

                drop(uploads.paint().submit()?);
                scratch.completed()
            })(),
        )?;

        let mut pixels = vec![0; row * HEIGHT as usize];
        step("readback", scratch.read_texture(ID, &mut pixels))?;

        let matches = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .all(|(index, pixel)| {
                *pixel == pattern(index % WIDTH as usize, index / WIDTH as usize)
            });

        if !matches {
            return step(
                "compare",
                Err(Error::other("texture differs from the pattern")),
            );
        }

        Ok(())
    }
}
