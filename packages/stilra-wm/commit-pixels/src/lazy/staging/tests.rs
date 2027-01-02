use super::take_damage;
use crate::lazy::COMMIT_LIMIT;
use wm_buffer::shm::copies::Prepared;
use wm_core_api::damage::Damage;
use wm_core_api::layout::Rect;

#[test]
fn prepared_rows_require_exact_clipped_damage_and_room_in_staging() {
    let bounds = Rect::new(0, 0, 100, 100);
    let mut current = Damage::new(200, 200);
    current.add(Rect::new(120, 0, 20, 20));
    current.add(Rect::new(50, 0, 80, 10));
    current.add(Rect::new(0, 20, 100, 10));
    let first = Rect::new(50, 0, 50, 10);
    let second = Rect::new(0, 20, 100, 10);
    let check = |damage, waiting, expected| {
        let mut prepared = Prepared::Copied {
            damage,
            regions: Vec::new(),
            diff: None,
        };
        let (rects, matches) =
            take_damage(&current, bounds, waiting, Some(&mut prepared), Vec::new());
        assert_eq!(rects, [first, second]);
        assert_eq!(matches, expected);
    };

    check(vec![first, second], COMMIT_LIMIT - 2, true);
    check(vec![first, second], COMMIT_LIMIT - 1, false);
    check(vec![second, first], 0, false);
    check(vec![first], 0, false);
    check(vec![bounds], 0, false);
    assert_eq!(
        take_damage(
            &current,
            bounds,
            0,
            Some(&mut Prepared::Inline(Vec::new())),
            Vec::new()
        ),
        (vec![first, second], false)
    );
}

#[test]
fn clipped_import_drops_outside_damage_and_rejects_rows_for_the_full_buffer() {
    let source = Rect::new(0, 0, 83, 541);
    let extent = Rect::new(0, 0, 83, 540);
    let edge = Rect::new(0, 538, 8, 3);
    let outside = Rect::new(70, 540, 8, 1);
    let mut damage = Damage::new(source.w, source.h);
    damage.add(edge);
    damage.add(outside);
    let mut rows = Prepared::Copied {
        damage: vec![edge, outside],
        regions: Vec::new(),
        diff: None,
    };

    let (clipped, reusable) = take_damage(&damage, extent, 0, Some(&mut rows), Vec::new());
    assert!(!reusable);
    assert_eq!(clipped, [Rect::new(0, 538, 8, 2)]);
    assert_eq!(
        take_damage(&damage, source, 0, None, Vec::new()).0,
        [edge, outside]
    );
}
