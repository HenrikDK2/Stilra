use super::*;

const MS: u64 = 1_000_000;
fn nominal(ms: u64) -> u64 {
    ms * MS
}

#[test]
fn entrance_staggers_settles_once_and_stops_asking() {
    let mut reveal = Reveal::new(nominal);
    let waiting = reveal.frame(900 * MS);
    assert!(waiting.levels == Levels::HIDDEN && !waiting.moving);
    assert!(reveal.begin(1_000 * MS) && !reveal.begin(1_001 * MS));
    let first = reveal.frame(1_000 * MS);
    assert!(first.moving && first.repaint);
    assert_eq!(first.levels.card, 0.0);
    let middle = reveal.frame(1_000 * MS + 120 * MS);
    assert!(middle.levels.clock > middle.levels.card);
    assert!(middle.levels.card > middle.levels.chrome);
    let end = reveal.frame(1_000 * MS + ENTER_MS * MS);
    assert!(end.levels.settled() && !end.moving && end.repaint);
    let idle = reveal.frame(1_000 * MS + 900 * MS);
    assert!(!idle.moving && !idle.repaint);
}

#[test]
fn reduced_motion_rests_and_leaves_at_once() {
    let mut reveal = Reveal::new(|_| 0);
    let frame = reveal.frame(5);
    assert!(frame.levels.settled() && !frame.moving);
    assert!(!reveal.leave(5) && reveal.left(5));
}

#[test]
fn exit_fades_to_hidden_then_reports_left() {
    let mut reveal = Reveal::new(nominal);
    reveal.begin(0);
    reveal.frame(0);
    reveal.frame(ENTER_MS * MS);
    assert!(reveal.leave(1_000 * MS) && !reveal.left(1_000 * MS));
    let half = reveal.frame(1_000 * MS + LEAVE_MS * MS / 2);
    assert!(half.levels.leaving && half.levels.card < 1.0 && half.levels.card > 0.0);
    let end = reveal.frame(1_000 * MS + LEAVE_MS * MS);
    assert_eq!(end.levels.card, 0.0);
    assert!(!end.moving && reveal.left(1_000 * MS + LEAVE_MS * MS));
}

#[test]
fn blur_clears_with_the_exit_only() {
    assert_eq!(Levels::SETTLED.unblur(), 0.0);
    assert_eq!(Levels::HIDDEN.unblur(), 0.0, "the entrance keeps the blur");
    let mut reveal = Reveal::new(nominal);
    reveal.begin(0);
    reveal.frame(ENTER_MS * MS);
    reveal.leave(1_000 * MS);
    let half = reveal.frame(1_000 * MS + LEAVE_MS * MS / 2).levels.unblur();
    assert!(half > 0.0 && half < 1.0);
    let end = reveal.frame(1_000 * MS + LEAVE_MS * MS).levels.unblur();
    assert_eq!(end, 1.0, "the last frame is sharp");
}

#[test]
fn entrance_rises_from_below_and_exit_lifts_away() {
    let travel = |per_thousand: i32| per_thousand * 10;
    let hidden = Levels::HIDDEN;
    assert_eq!(hidden.offsets(travel), (200, 280));
    assert_eq!(Levels::SETTLED.offsets(travel), (0, 0));
    let gone = Levels {
        leaving: true,
        ..hidden
    };
    assert_eq!(gone.offsets(travel), (-80, -120));
}

#[test]
fn dot_pop_restarts_on_growth_only() {
    let mut pop = Pop::new(nominal);
    pop.observe(1, 0);
    assert!(pop.moving(50 * MS) && pop.amount(50 * MS) < 1.0);
    pop.observe(2, 200 * MS);
    assert!(pop.moving(210 * MS));
    pop.observe(1, 400 * MS);
    assert!(!pop.moving(400 * MS) && pop.amount(400 * MS) == 1.0);
    assert_eq!(Pop::new(|_| 0).amount(0), 1.0);
}

#[test]
fn reversing_reveal_preserves_visible_levels_and_offsets() {
    for now in [0, 30, 85, 180, 320] {
        let mut reveal = Reveal::new(|ms| ms);
        reveal.begin(0);
        let before = reveal.frame(now).levels;
        assert!(reveal.leave(now));
        let after = reveal.frame(now).levels;
        assert_eq!(before.offsets(|n| n * 10), after.offsets(|n| n * 10));
        assert_eq!(
            (after.clock, after.card, after.chrome),
            (before.clock, before.card, before.chrome)
        );
        let mid = reveal.frame(now + LEAVE_MS / 2).levels;
        assert!(
            mid.clock <= before.clock && mid.card <= before.card && mid.chrome <= before.chrome
        );
        assert_eq!(reveal.frame(now + LEAVE_MS).levels.card, 0.0);
    }
}
