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
