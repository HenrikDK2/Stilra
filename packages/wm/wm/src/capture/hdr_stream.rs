//! Portal output streams that publish the composed PQ image in packed MemFd slots.

use super::source::ShareSource;
use super::stream::Placement;
use super::{
    damage::FrameDamage, slot_write::Picture, stream::Stream, stream_cursor::Mode, target::Target,
};

use crate::{backend::kms::Pixels, state::State};
use std::{io, sync::Arc};

pub(crate) const XR30: u32 = u32::from_le_bytes(*b"XR30");
const PIXELS_PER_WRITE: usize = 256;

impl State {
    pub(super) fn share_pq_pixels(&self) -> Option<&Arc<Vec<u32>>> {
        let Pixels::Memory(words) = &self.render.output_color.as_ref()?.pixels else {
            return None;
        };

        self.capture.exclude.is_empty().then_some(words)
    }
}

impl super::Capture {
    pub(crate) fn reads_pq_stream(&self) -> bool {
        self.streams.iter().any(|stream| stream.pq_offered)
    }
}

impl Stream {
    pub(crate) fn offers_pq(&self, readable: bool) -> bool {
        readable
            && self.cursor.mode != Mode::Embedded
            && matches!(self.source, ShareSource::Output { .. })
    }
}

/// Use nearest sampling when the portal requests smaller slots. Keep packed
/// channel fields intact. Missing content and padding use PQ black.
pub(super) fn write(
    target: &Target,
    damage: &FrameDamage,
    picture: &Picture,
    frame: Option<&[u32]>,
    width: usize,
) -> io::Result<()> {
    let source = frame
        .zip(picture.placement)
        .filter(|_| picture.card.is_none());
    let blank = picture.card.map_or(0, |[blue, green, red, _]| {
        let [red, green, blue] = [red, green, blue].map(|code| {
            let nits = 203. * (f32::from(code) / 255.).powf(2.2);
            (stilra_color::pq_encode(nits) * 1023.).round() as u32
        });

        red << 20 | green << 10 | blue
    });
    let mut row = [[0; 4]; PIXELS_PER_WRITE];

    for rect in damage.rects() {
        for y in rect.y..rect.y + rect.h {
            #[cfg(target_endian = "little")]
            if let Some(words) = source.and_then(|(frame, placement)| {
                unscaled_row(frame, placement, width, rect.x, y, rect.w)
            }) {
                target.write_span(rect.x, y, stilra_sys::memory::pixel_bytes(words))?;
                continue;
            }

            let mut x = rect.x;

            while x < rect.x + rect.w {
                let count = PIXELS_PER_WRITE.min((rect.x + rect.w - x) as usize);

                for (offset, pixel) in row[..count].iter_mut().enumerate() {
                    let word = source.map_or(blank, |(frame, placement)| {
                        sample(frame, placement, width, x + offset as i32, y)
                    });
                    *pixel = word.to_le_bytes();
                }

                target.write_span(x, y, row[..count].as_flattened())?;
                x += count as i32;
            }
        }
    }

    Ok(())
}

#[cfg(target_endian = "little")]
fn unscaled_row(
    frame: &[u32],
    placement: Placement,
    width: usize,
    x: i32,
    y: i32,
    count: i32,
) -> Option<&[u32]> {
    let dest = placement.content;
    let src = placement.source;
    let local_x = x - dest.x;
    let local_y = y - dest.y;

    if dest.w != src.w
        || dest.h != src.h
        || local_x < 0
        || local_x + count > dest.w
        || !(0..dest.h).contains(&local_y)
    {
        return None;
    }

    let start = (src.y + local_y) as usize * width + (src.x + local_x) as usize;
    frame.get(start..start + count as usize)
}

fn sample(frame: &[u32], placement: Placement, width: usize, x: i32, y: i32) -> u32 {
    let dest = placement.content;
    let src = placement.source;
    let local_x = x - dest.x;
    let local_y = y - dest.y;

    if !(0..dest.w).contains(&local_x) || !(0..dest.h).contains(&local_y) {
        return 0;
    }

    let sx = src.x + local_x * src.w / dest.w;
    let sy = src.y + local_y * src.h / dest.h;

    frame[sy as usize * width + sx as usize]
}
