//! Visible parts of a staged commit after newer commits have overwritten it.
use super::Area;
use super::texture::BYTES_PER_PIXEL;
use super::upload_region::region_copy;
use stilra_sys_vulkan_ffi::ffi::BufferImageCopy;

/// Keep recording work bounded when commits form a fragmented grid.
const MAX_REGIONS: usize = 16;
/// Bound the total pair comparisons in a burst.
const MAX_LOOKAHEAD: usize = 16;

pub enum Regions<'a> {
    Whole,
    Visible(&'a [Area]),
    Fragmented,
}

pub fn visible(
    area: Area,
    newer: impl ExactSizeIterator<Item = Area>,
    parts: &mut Vec<Area>,
) -> Regions<'_> {
    if newer.len() > MAX_LOOKAHEAD {
        return Regions::Fragmented;
    }

    parts.clear();

    for cover in newer {
        if parts.is_empty() {
            if !overlaps(area, cover) {
                continue;
            }
            parts.push(area);
        }

        let mut i = parts.len();
        while i != 0 {
            i -= 1;
            if overlaps(parts[i], cover) {
                let part = parts.swap_remove(i);
                parts.extend(subtract(part, cover));
                if parts.len() > MAX_REGIONS {
                    return Regions::Fragmented;
                }
            }
        }

        if parts.is_empty() {
            return Regions::Visible(parts);
        }
    }

    if parts.is_empty() {
        Regions::Whole
    } else {
        Regions::Visible(parts)
    }
}

fn right(area: Area) -> i32 {
    area.x + area.width as i32
}

fn bottom(area: Area) -> i32 {
    area.y + area.height as i32
}

fn overlaps(first: Area, second: Area) -> bool {
    first.x < right(second)
        && second.x < right(first)
        && first.y < bottom(second)
        && second.y < bottom(first)
}

fn subtract(area: Area, cover: Area) -> impl Iterator<Item = Area> {
    let left = area.x.max(cover.x);
    let top = area.y.max(cover.y);
    let right_edge = right(area).min(right(cover));
    let bottom_edge = bottom(area).min(bottom(cover));

    [
        (area.x, area.y, right(area), top),
        (area.x, bottom_edge, right(area), bottom(area)),
        (area.x, top, left, bottom_edge),
        (right_edge, top, right(area), bottom_edge),
    ]
    .into_iter()
    .filter_map(|(x, y, right, bottom)| {
        (right > x && bottom > y).then_some(Area {
            x,
            y,
            width: (right - x) as u32,
            height: (bottom - y) as u32,
        })
    })
}

/// Reads the remaining rectangle from the original packed staging rows.
pub fn copy(packed: Area, area: Area) -> BufferImageCopy {
    let row = (area.y - packed.y) as u64;
    let column = (area.x - packed.x) as u64;
    let offset = (row * u64::from(packed.width) + column) * BYTES_PER_PIXEL as u64;
    let row_length = if packed.width == area.width {
        0
    } else {
        packed.width
    };
    region_copy(offset, row_length, area)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn surviving_parts_copy_only_texels_the_next_commits_need() {
        let whole = rect(2, 1, 2000, 1000);
        let newer = [
            rect(20, 1, 1920, 950),
            rect(25, 3, 10, 20),
            rect(2500, 3, 20, 30),
        ];
        let mut parts = Vec::new();
        let Regions::Visible(parts) = visible(whole, newer.into_iter(), &mut parts) else {
            panic!("newer commit should clip earlier staging");
        };
        assert_eq!(parts.len(), 3);
        let bytes: u32 = parts.iter().map(|r| r.width * r.height * 4).sum();
        assert_eq!(bytes, 704_000);
        let right = parts.iter().find(|r| r.x == 1940).unwrap();
        let copy = copy(whole, *right);
        assert_eq!(copy.buffer_offset, 7752);
        assert_eq!(copy.buffer_row_length, 2000);
    }
}
