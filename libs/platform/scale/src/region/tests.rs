use super::*;

thread_local! {
    /// Rectangles that `subtract_into` compared with its cut.
    pub(super) static COMPARED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[test]
fn disjoint_cards_never_allocate_split_storage() {
    let mut cards = Region::default();
    for i in 0..51 {
        cards.add(Rect::new(i * 4, 0, 4, 8));
    }
    let mut remaining = Region::default();
    let mut scratch = Region::default();
    let result = cards.split(&mut remaining, &mut scratch);
    assert!(result == cards);
    assert_eq!((remaining.0.capacity(), scratch.0.capacity()), (0, 0));
    let allocation = result.0.as_ptr();
    let mut region = result;
    region.subtract(Rect::new(0, 8, 100, 1));
    assert_eq!(allocation, region.0.as_ptr());
}

#[test]
fn split_keeps_piece_order_through_multiple_overlaps() {
    let mut region = Region::default();
    for x in [2, 6] {
        region.add(Rect::new(x, 0, 2, 10));
    }
    region.add(Rect::new(0, 0, 10, 10));
    let result = region.disjoint();
    let starts: Vec<_> = result.iter().map(|r| r.x).collect();
    assert_eq!(starts, [2, 6, 0, 4, 8]);
    assert!(result.iter().all(|r| r.w == 2));
}

#[test]
fn rect_count_is_capped() {
    let mut region = Region::default();

    for x in 0..100_000 {
        region.add(Rect::new(x, 0, 1, 1));
    }

    assert!(region.len() <= MAX_RECTS);

    for x in 0..1000 {
        region.subtract(Rect::new(x, 0, 1, 1));
    }

    assert!(region.len() <= MAX_RECTS);
}

#[test]
fn many_tile_coverage_is_bounded() {
    let mut region = Region::default();

    for x in 0..2000 {
        for y in 0..50 {
            region.add(Rect::new(x, y, 1, 1));
        }
    }

    let start = std::time::Instant::now();
    region.cache_coverage(Rect::new(0, 0, 2000, 50));
    assert!(start.elapsed() < std::time::Duration::from_millis(100));
}

#[test]
fn disjoint_overlapping_grid_stays_bounded() {
    let mut region = Region::default();

    for i in 0..128 {
        region.add(Rect::new(i * 2, 0, 1, 256));
        region.add(Rect::new(0, i * 2, 256, 1));
    }

    let start = std::time::Instant::now();
    let disjoint = region.disjoint();
    assert!(disjoint.len() <= MAX_RECTS);
    assert!(start.elapsed() < std::time::Duration::from_millis(100));
}

#[test]
fn cache_coverage_ignores_empty_and_overflowing_bounds() {
    let mut region = Region::default();
    region.cache_coverage(Rect::new(0, 0, 0, 10));
    region.cache_coverage(Rect::new(0, 0, 10, -1));
    region.cache_coverage(Rect::new(i32::MAX, 0, 10, 10));
    assert!(region.is_empty());
}

/// Whether `region` covers `bounds`, by sweeping bands of rows: slow, and never gives up.
fn swept(region: &Region, bounds: Rect) -> bool {
    let (Some(right), Some(bottom)) = (
        bounds.x.checked_add(bounds.w),
        bounds.y.checked_add(bounds.h),
    ) else {
        return false;
    };
    let mut y = bounds.y;

    while y < bottom {
        let mut next_y = bottom;
        let mut x = bounds.x;

        while x < right {
            let mut next_x = x;

            for r in &region.0 {
                let end_y = r.y.saturating_add(r.h);

                if r.y <= y && y < end_y && r.x <= x && x < r.x.saturating_add(r.w) {
                    next_x = next_x.max(r.x.saturating_add(r.w));
                    next_y = next_y.min(end_y);
                }
            }

            if next_x == x {
                return false;
            }

            x = next_x;
        }

        // Every interval used above remains covered through this band.
        y = next_y;
    }

    true
}

#[test]
fn coverage_matches_a_full_sweep_on_random_regions() {
    let bounds = Rect::new(-3, 2, 12, 9);
    let mut state = 1u32;
    let mut random = |limit: i32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state % limit as u32) as i32
    };
    let mut covered = 0;

    for round in 0..2_000 {
        let mut region = Region::default();

        for _ in 0..random(100) {
            let (x, y) = (random(16) - 5, random(13));
            region.add(Rect::new(x, y, random(8), random(8)));
        }

        let expected = swept(&region, bounds);
        assert_eq!(region.fills(bounds), expected, "round {round}");
        region.cache_coverage(bounds);
        assert_eq!(region.covers(bounds), expected, "round {round}");
        covered += usize::from(expected);
    }

    assert!((100..1_900).contains(&covered), "{covered} covered");
}

#[test]
fn coverage_work_is_at_most_quadratic() {
    let columns: Vec<_> = (0..256).map(|x| Rect::new(x, 0, 1, 256)).collect();
    // Every column starts and ends on its own row: 256 bands of up to 256 steps for a sweep.
    let stairs: Vec<_> = (0..256).map(|x| Rect::new(x, -x, 1, 512)).collect();
    let tiles: Vec<_> = (0..256)
        .map(|i| Rect::new(i % 16 * 16, i / 16 * 16, 16, 16))
        .collect();

    for (rects, most) in [(columns, 256), (stairs, 256), (tiles, 256 * 16)] {
        let mut region = Region(rects);
        COMPARED.set(0);
        region.cache_coverage(Rect::new(0, 0, 256, 256));
        assert!(region.covers(Rect::new(0, 0, 256, 256)));
        assert!(COMPARED.get() <= most, "{} compared", COMPARED.get());
    }
}

/// Separate dots leave more pieces than a region keeps before the halves cover everything.
#[test]
fn coverage_gives_up_when_the_rest_has_too_many_pieces() {
    let mut region = Region::default();

    for i in 0..14 * 18 {
        region.add(Rect::new(i % 18 * 2 + 1, i / 18 * 2 + 1, 1, 1));
    }

    region.add(Rect::new(0, 0, 20, 29));
    region.add(Rect::new(20, 0, 17, 29));
    let bounds = Rect::new(0, 0, 37, 29);
    assert!(swept(&region, bounds));
    COMPARED.set(0);
    region.cache_coverage(bounds);
    assert!(!region.covers(bounds));
    assert!(COMPARED.get() <= MAX_RECTS * MAX_RECTS);
}

#[test]
fn full_region_stays_bounded_across_distinct_queries() {
    let mut region = Region((0..256).map(|x| Rect::new(x, 0, 1, 16)).collect());
    for x in 0..128 {
        let bounds = Rect::new(x, 0, 256 - x, 16);
        region.cache_coverage(bounds);
        assert!(region.covers(bounds));
        assert_eq!(region.len(), MAX_RECTS);
    }

    assert!(!region.covers(Rect::new(0, 0, 257, 16)));
}
