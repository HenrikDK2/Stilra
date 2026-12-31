use super::{Area, Extent2D, Offset2D, Rect2D};

/// A subarea is useful only for well-formed nonempty partial damage.
/// The normal draw validation still rejects invalid scissors.
pub fn bounds(size: Extent2D, step: Extent2D, damage: &[Area]) -> Option<Rect2D> {
    if damage.is_empty() || step.width == 0 || step.height == 0 {
        return None;
    }
    let (mut x, mut y, mut right, mut bottom) = (size.width, size.height, 0, 0);
    for clip in damage {
        if clip.width == 0 || clip.height == 0 {
            return None;
        }
        let (left, top) = (u32::try_from(clip.x).ok()?, u32::try_from(clip.y).ok()?);
        x = x.min(left);
        y = y.min(top);
        right = right.max(left.checked_add(clip.width)?);
        bottom = bottom.max(top.checked_add(clip.height)?);
    }
    if right > size.width || bottom > size.height {
        return None;
    }
    x -= x % step.width;
    y -= y % step.height;
    right = right.checked_next_multiple_of(step.width)?.min(size.width);
    bottom = bottom
        .checked_next_multiple_of(step.height)?
        .min(size.height);
    if x == 0 && y == 0 && right == size.width && bottom == size.height {
        return None;
    }
    Some(Rect2D {
        offset: Offset2D {
            x: x as i32,
            y: y as i32,
        },
        extent: Extent2D {
            width: right - x,
            height: bottom - y,
        },
    })
}

/// Buffers up to `clips.len()` damage rects and computes a render-pass subarea when
/// `preserved` and `hdr-damage-area` are active; returns `(region, buffered_count)`.
pub fn damage_region(
    canvas: &super::Canvas,
    extent: Extent2D,
    granularity: Extent2D,
    preserved: bool,
    damage: &mut std::iter::Peekable<std::iter::Fuse<impl Iterator<Item = Area>>>,
    clips: &mut [Area; 64],
) -> (Option<Rect2D>, usize) {
    let mut count = 0;
    // opt-switch: owner=gpu since=2026-12-20
    let region = if preserved && stilra_sys::opt!("hdr-damage-area") {
        for clip in damage.by_ref().take(clips.len()) {
            clips[count] = clip;
            count += 1;
        }

        if damage.peek().is_none() {
            let local = clips.map(|clip| canvas.local(clip));
            bounds(extent, granularity, &local[..count])
        } else {
            None
        }
    } else {
        None
    };

    if region.is_some() {
        stilra_sys::opt_active!("hdr-damage-area");
    }

    (region, count)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;
    const SIZE: Extent2D = Extent2D {
        width: 3840,
        height: 2160,
    };
    const STEP: Extent2D = Extent2D {
        width: 32,
        height: 32,
    };
    const RECT: Area = Area {
        x: 64,
        y: 32,
        width: 128,
        height: 128,
    };

    #[test]
    fn aligned_damage_keeps_global_coordinates() {
        let area = bounds(SIZE, STEP, &[RECT]).unwrap();
        assert_eq!((area.offset.x, area.offset.y), (64, 32));
        assert_eq!(area.extent.width * area.extent.height, 16_384);
    }

    #[test]
    fn outward_union_is_clamped_to_attachment_edges() {
        let a = Area {
            x: 3800,
            y: 2111,
            width: 1,
            height: 2,
        };
        let b = Area {
            x: 3839,
            y: 2159,
            width: 1,
            height: 1,
        };
        let area = bounds(SIZE, STEP, &[a, b]).unwrap();
        assert_eq!((area.offset.x, area.offset.y), (3776, 2080));
        assert_eq!((area.extent.width, area.extent.height), (64, 80));
    }

    #[test]
    fn invalid_empty_and_opposite_corner_damage_use_full_pass() {
        for bad in [
            Area { x: -1, ..RECT },
            Area { width: 0, ..RECT },
            Area {
                height: u32::MAX,
                ..RECT
            },
        ] {
            assert!(bounds(SIZE, STEP, &[bad]).is_none());
        }
        assert!(bounds(SIZE, STEP, &[]).is_none());
        assert!(bounds(SIZE, Extent2D::default(), &[RECT]).is_none());
        let opposite = [
            Area { x: 0, y: 0, ..RECT },
            Area {
                x: 3839,
                y: 2159,
                width: 1,
                height: 1,
            },
        ];
        assert!(bounds(SIZE, STEP, &opposite).is_none());
    }
}
