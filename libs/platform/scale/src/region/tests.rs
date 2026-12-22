use super::*;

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
