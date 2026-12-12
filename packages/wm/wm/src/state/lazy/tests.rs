use super::*;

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
        let (rects, matches) = take_damage(&current, bounds, waiting, Some(&mut prepared));
        assert_eq!(rects, [first, second]);
        assert_eq!(matches, expected);
    };

    check(vec![first, second], COMMIT_LIMIT - 2, true);
    check(vec![first, second], COMMIT_LIMIT - 1, false);
    check(vec![second, first], 0, false);
    check(vec![first], 0, false);
    check(vec![bounds], 0, false);
    assert_eq!(
        take_damage(&current, bounds, 0, Some(&mut Prepared::Inline(Vec::new()))),
        (vec![first, second], false)
    );
}
