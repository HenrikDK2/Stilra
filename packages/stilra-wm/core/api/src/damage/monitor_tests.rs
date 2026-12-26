use super::*;

const DESKTOP: (i32, i32) = (300, 100);
const RIGHT: Rect = Rect {
    x: 100,
    y: 0,
    w: 200,
    h: 80,
};

#[test]
fn damage_across_the_edge_of_a_monitor_reaches_both_sides() {
    let mut damage = Damage::of_monitor(RIGHT, DESKTOP);
    let mut desktop = Damage::new(DESKTOP.0, DESKTOP.1);

    damage.add(Rect::new(90, 70, 20, 20));
    damage.take_beside(&mut desktop);

    assert_eq!(
        damage.iter().collect::<Vec<_>>(),
        [Rect::new(100, 70, 10, 10)]
    );
    let beside: Vec<_> = desktop.iter().collect();
    assert_eq!(beside.iter().copied().map(area).sum::<i64>(), 300);
    assert!(beside.iter().all(|rect| rect.clip(RIGHT).is_empty()));
}

#[test]
fn a_whole_desktop_leaves_the_monitor_covered_by_one_rectangle() {
    let mut damage = Damage::of_monitor(RIGHT, DESKTOP);
    let mut desktop = Damage::new(DESKTOP.0, DESKTOP.1);

    damage.add(Rect::new(0, 0, 300, 100));
    assert_eq!(damage.iter().collect::<Vec<_>>(), [RIGHT]);

    // Drawing clears the monitor's own damage, not what the others still have to draw.
    damage.clear();
    damage.take_beside(&mut desktop);
    assert!(!desktop.is_empty());
    let mut again = Damage::new(DESKTOP.0, DESKTOP.1);
    damage.take_beside(&mut again);
    assert!(again.is_empty());
}

/// What is drawn over the scene says nothing about the scene, wherever it goes.
#[test]
fn only_scene_damage_counts_as_a_change_of_the_scene() {
    let whole = Rect::new(0, 0, 200, 100);
    let left = Rect::new(0, 0, 100, 100);
    let mut damage = Damage::of_monitor(left, (200, 100));
    damage.add_over(whole);
    assert!(!damage.is_empty() && !damage.changes_scene());

    let mut desktop = Damage::new(200, 100);
    damage.take_beside(&mut desktop);
    assert!(!desktop.is_empty() && !desktop.changes_scene());

    // Damage that is covered already is news of the scene all the same.
    desktop.add(Rect::new(150, 10, 4, 4));
    assert!(desktop.changes_scene());
    assert_eq!(desktop.iter().count(), 1);

    // It goes to the monitor that shows it and to no other.
    let mut right = Damage::new(200, 100);
    right.add_all(&desktop, Rect::new(100, 0, 100, 100));
    assert!(right.changes_scene());
    damage.clear();
    damage.add_all(&desktop, left);
    assert!(damage.is_empty() && !damage.changes_scene());

    // Whole damage replaces what was there, not what is known about it.
    desktop.add_over(whole);
    assert!(desktop.changes_scene());
    desktop.clear();
    assert!(!desktop.changes_scene());
}
