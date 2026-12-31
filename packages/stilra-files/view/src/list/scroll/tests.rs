#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::List;
use crate::paint::ScrollPaint;
use files_core::{Entries, Kind, Sort};
use files_dialogs::layout::Layout;
use stilra_app::{Size, scroll_step, ui::Rect, wl::Scale};

fn populated_list(count: usize) -> (List, Layout) {
    let mut entries = Entries::default();
    for i in 0..count {
        entries
            .push(format!("item-{i:04}.txt").as_ref(), Kind::File)
            .unwrap();
    }
    entries.view(Sort::default(), false, "");
    let layout = Layout::initial(Size::new(1240, 780), 200, Default::default(), None, None);
    let list = List {
        entries,
        ..Default::default()
    };
    (list, layout)
}

fn drive_and_check_glide(start: i32, notches: f64, burst: usize, units: u32, label: &str) {
    const MS: u64 = 1_000_000;
    const VSYNC_NS: u64 = 8_333_333; // 120 Hz

    let step = scroll_step(Scale::from_units(units));
    let (mut list, layout) = populated_list(200);
    list.scroll = start;
    list.sync_scroller(layout);

    let mut now = 1_000 * MS;
    for i in 0..burst {
        list.scroller.wheel(now, notches);
        if i + 1 < burst {
            let _ = list.tick_scroller(now, step);
            now += 30 * MS;
        }
    }
    let goal = list.scroller.goal().round() as i32;
    let direction = (goal - start).signum();
    assert_ne!(direction, 0, "{label}: glide must move");

    let mut prev = list.scroll;
    let mut prev_raw = prev;
    let mut raw_probe = list.scroller.clone();
    let mut stall = 0usize;
    let mut ticks = 0usize;

    loop {
        let _ = raw_probe.tick(now);
        let raw = raw_probe.offset();
        let raw_delta = raw - prev_raw;
        prev_raw = raw;

        let (moved, animating) = list.tick_scroller(now, step);
        let delta = list.scroll - prev;

        assert!(
            delta * direction >= 0,
            "{label} ({start}->{goal}): reversal delta={delta} at {prev}->{}",
            list.scroll
        );
        // Full-glide bound: any excess over the natural spring step is bounded by
        // step - 1 only for small blit-snapped scales (step <= 4), and 0 otherwise.
        let allowed_excess = if step > 1 && step <= 4 { step - 1 } else { 0 };
        assert!(
            delta.abs() <= raw_delta.abs() + allowed_excess,
            "{label} ({start}->{goal}): jump delta={delta} raw_delta={raw_delta} step={step}"
        );
        if moved {
            stall = 0;
        } else if animating {
            stall += 1;
            assert!(
                stall <= 2,
                "{label} ({start}->{goal}): stalled {stall} frames at {}",
                list.scroll
            );
        }
        prev = list.scroll;
        if !animating {
            break;
        }
        now = if moved {
            now + VSYNC_NS
        } else {
            list.scroll_deadline(now, true)
                .expect("animating scroll without frame callback must schedule a deadline")
        };
        ticks += 1;
        assert!(ticks < 120, "{label} ({start}->{goal}): failed to settle");
    }

    assert_eq!(list.scroll, goal, "{label}: exact goal");
    assert_eq!(
        list.scroll_deadline(now, true),
        None,
        "{label}: idle after settle"
    );
    let (late_moved, late_animating) = list.tick_scroller(now + 1_000 * MS, step);
    assert!(
        !late_moved && !late_animating && list.scroll == goal,
        "{label}: delayed jump after settle"
    );
}

#[test]
fn single_notch_and_short_burst_are_monotonic_and_stall_free_both_directions() {
    for (units, label) in [(120, "1.0x"), (138, "1.15x"), (150, "1.25x"), (180, "1.5x")] {
        // Down & up single notches plus short bursts (covers 0->72, 200->128, 0->216).
        drive_and_check_glide(0, 1.0, 1, units, label);
        drive_and_check_glide(200, -1.0, 1, units, label);
        drive_and_check_glide(0, 1.0, 3, units, label);
        drive_and_check_glide(400, -1.0, 3, units, label);
    }

    // Reviewer's exact non-multiple-of-step edge targets (100->27, 0->199, 200->1).
    for (units, start, goal, label) in [
        (138, 200, 128, "1.15x up 200->128"),
        (150, 100, 27, "1.25x up 100->27"),
        (138, 0, 199, "1.15x down 0->199"),
        (138, 200, 1, "1.15x up 200->1"),
    ] {
        let step = scroll_step(Scale::from_units(units));
        let (mut list, layout) = populated_list(200);
        list.scroll = start;
        list.sync_scroller(layout);
        let mut now = 1_000_000_000u64;
        list.scroller.scroll_to(now, f64::from(goal));
        let direction = (goal - start).signum();
        let mut prev = start;
        let mut stall = 0usize;
        while {
            let (moved, animating) = list.tick_scroller(now, step);
            let delta = list.scroll - prev;
            assert!(
                delta * direction >= 0,
                "{label}: reversal {prev}->{}",
                list.scroll
            );
            stall = if moved || !animating { 0 } else { stall + 1 };
            assert!(stall <= 2, "{label}: stalled {stall} frames");
            prev = list.scroll;
            now += 8_333_333;
            animating
        } {}
        assert_eq!(list.scroll, goal, "{label}: exact goal");
    }
}

#[test]
fn touchpad_fling_remains_enabled_and_settles_with_deadline() {
    const MS: u64 = 1_000_000;
    let (mut list, layout) = populated_list(200);
    list.sync_scroller(layout);

    list.scroller.pan(10 * MS, 40.0);
    list.scroller.pan(20 * MS, 40.0);
    list.scroller.stop(25 * MS);
    assert!(
        list.scroller.animating(),
        "touchpad fling must stay enabled"
    );

    let mut now = 25 * MS;
    let before = list.scroller.offset();
    while let Some(next) = list.scroll_deadline(now, true) {
        now = next;
        let (_, animating) = list.tick_scroller(now, 1);
        if !animating {
            break;
        }
    }
    assert!(list.scroll > before, "touchpad fling must coast forward");
    assert_eq!(list.scroll_deadline(now, true), None);
}

#[test]
fn scroll_deadline_respects_can_step_and_saturates() {
    let (mut list, layout) = populated_list(200);
    list.sync_scroller(layout);
    list.scroller.wheel(10, 1.0);

    assert_eq!(list.scroll_deadline(10, false), None);
    assert_eq!(list.scroll_deadline(u64::MAX - 5, true), Some(u64::MAX));
}

#[test]
fn scroll_paint_copy_keeps_pending_on_busy_buffer_and_clears_on_noop() {
    let area = Rect::new(200, 72, 1000, 680);
    let mut paint = ScrollPaint::Copy {
        pending: true,
        presented: Some((area, 100)),
    };

    // Busy buffer while scroll moved: presented != current -> MUST keep pending.
    paint.clear_if_noop(true, false, (area, 120));
    assert!(matches!(paint, ScrollPaint::Copy { pending: true, .. }));

    // Busy buffer while damage is non-empty (or viewport active) -> MUST keep pending.
    paint.clear_if_noop(false, false, (area, 100));
    assert!(matches!(paint, ScrollPaint::Copy { pending: true, .. }));
    paint.clear_if_noop(true, true, (area, 100));
    assert!(matches!(paint, ScrollPaint::Copy { pending: true, .. }));

    // True no-op: no damage, no viewport, and scroll matches presented -> clears pending.
    paint.clear_if_noop(true, false, (area, 100));
    assert!(matches!(paint, ScrollPaint::Copy { pending: false, .. }));

    // Recording a successful paint clears pending and updates presented.
    paint.record_painted(Some((area, 120)));
    assert!(matches!(
        paint,
        ScrollPaint::Copy {
            pending: false,
            presented: Some((_, 120)),
        }
    ));
}

#[test]
fn reset_for_visit_preserves_scroll_only_on_same_folder_reload() {
    let (mut list, layout) = populated_list(200);
    list.scroll = 300;
    list.sync_scroller(layout);

    let (fresh, _) = populated_list(200);
    list.reset_for_visit(fresh.entries, true);
    assert_eq!(list.scroll, 300, "same-folder reload must keep scroll");

    let (other, _) = populated_list(200);
    list.reset_for_visit(other.entries, false);
    assert_eq!(list.scroll, 0, "navigating to another folder resets scroll");
}
