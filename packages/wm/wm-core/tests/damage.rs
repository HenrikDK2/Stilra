//! Superseded damage must not schedule duplicate paints or consume region slots.
use wm_core::{damage::Damage, layout::Rect};

fn contains(rect: Rect, x: i32, y: i32) -> bool {
    x >= rect.x && x < rect.x + rect.w && y >= rect.y && y < rect.y + rect.h
}

#[test]
fn covering_damage_replaces_nested_rectangles_without_growing_coverage() {
    let mut damage = Damage::new(100, 100);
    let outside = Rect::new(80, 80, 8, 8);
    let cover = Rect::new(10, 10, 50, 50);
    for rect in [Rect::new(20, 20, 8, 8), outside, Rect::new(40, 40, 8, 8)] {
        damage.add(rect);
    }
    damage.add(cover);
    assert_eq!(damage.iter().collect::<Vec<_>>(), [outside, cover]);

    for y in 0..100 {
        for x in 0..100 {
            assert_eq!(
                damage.iter().any(|rect| contains(rect, x, y)),
                contains(outside, x, y) || contains(cover, x, y),
            );
        }
    }
}

#[test]
fn covering_damage_recovers_slots_before_overflow_merging() {
    let mut damage = Damage::new(5120, 1440);
    for x in 0..64 {
        damage.add(Rect::new(x * 2, 0, 1, 100));
    }
    let cover = Rect::new(0, 0, 128, 100);
    damage.add(cover);
    damage.add(Rect::new(5000, 1300, 1, 1));
    assert_eq!(damage.iter().count(), 2);
    assert_eq!(damage.iter().next(), Some(cover));
}

#[test]
fn clipping_and_crossing_rectangles_keep_exact_coverage() {
    let mut damage = Damage::new(32, 24);
    let input = [
        Rect::new(-4, -4, 12, 12),
        Rect::new(6, 6, 12, 4),
        Rect::new(8, 4, 4, 12),
        Rect::new(-8, -8, 20, 20),
        Rect::new(10, 10, 30, 30),
        Rect::new(2, 2, 3, 3),
    ];
    for (index, rect) in input.into_iter().enumerate() {
        damage.add(rect);
        for y in 0..24 {
            for x in 0..32 {
                let expected = input[..=index].iter().any(|&r| contains(r, x, y));
                assert_eq!(damage.iter().any(|r| contains(r, x, y)), expected);
            }
        }
    }
}

#[test]
fn projection_can_replace_earlier_rectangles_without_losing_unread_ones() {
    let mut damage = Damage::new(100, 100);
    for x in [0, 20, 40, 60] {
        damage.add(Rect::new(x, 0, 5, 5));
    }
    let mut visited = Vec::new();
    damage.project(|rect| {
        visited.push(rect.x);
        match rect.x {
            20 => Rect::new(0, 0, 30, 10),
            40 => Rect::new(0, 0, 50, 10),
            _ => rect,
        }
    });
    assert_eq!(visited, [0, 20, 40, 60]);
    assert_eq!(
        damage.iter().collect::<Vec<_>>(),
        [Rect::new(0, 0, 50, 10), Rect::new(60, 0, 5, 5)],
    );
}
