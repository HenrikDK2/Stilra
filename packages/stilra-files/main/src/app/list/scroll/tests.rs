use super::List;
use crate::app::{filter::Focus, layout::Layout};
use files_core::{Column, Entries, Kind, Sort};
use stilra_app::{Size, scroll_step, wl::Scale};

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

#[test]
fn single_notch_and_short_burst_settle_without_delayed_jump_at_integer_and_fractional_scales() {
    const MS: u64 = 1_000_000;
    const VSYNC_NS: u64 = 8_333_333; // 120 Hz

    for (units, label) in [(120, "1.0x"), (138, "1.15x"), (150, "1.25x"), (180, "1.5x")] {
        let step = scroll_step(Scale::from_units(units));

        // 1) Single wheel notch followed by stopped input.
        let (mut list, layout) = populated_list(200);
        list.sync_scroller(layout);
        let mut now = 1_000 * MS;
        list.scroller.wheel(now, 1.0);
        let goal = list.scroller.goal().round() as i32;
        assert_eq!(goal, 72, "{label}: single notch goal");

        let mut offsets = vec![list.scroll];
        let mut ticks = 0usize;
        loop {
            let (moved, animating) = list.tick_scroller(now, step);
            if moved {
                offsets.push(list.scroll);
            }
            if !animating {
                break;
            }
            // Simulate Copy-mode DamageSurface: a frame callback arrives only when
            // `scroll` actually moved; otherwise only `scroll_deadline` wakes the loop.
            now = if moved {
                now + VSYNC_NS
            } else {
                list.scroll_deadline(now, false)
                    .expect("animating scroll without frame callback must schedule a deadline")
            };
            ticks += 1;
            assert!(ticks < 100, "{label}: single notch failed to settle");
        }

        assert_eq!(list.scroll, goal, "{label}: reached single-notch goal");
        assert!(
            offsets.windows(2).all(|w| w[0] <= w[1]),
            "{label}: monotonic"
        );
        assert!(offsets.len() >= 3, "{label}: smooth animation: {offsets:?}");
        // Settled: no timer remains armed and a 1s later wakeup must not jump.
        assert_eq!(list.scroll_deadline(now, false), None);
        let (late_moved, late_animating) = list.tick_scroller(now + 1_000 * MS, step);
        assert!(!late_moved && !late_animating && list.scroll == goal);

        // 2) Short burst of 3 notches followed by stopped input.
        let (mut list, layout) = populated_list(200);
        list.sync_scroller(layout);
        let mut now = 1_000 * MS;
        for _ in 0..3 {
            list.scroller.wheel(now, 1.0);
            let _ = list.tick_scroller(now, step);
            now += 30 * MS;
        }
        let burst_goal = list.scroller.goal().round() as i32;
        assert!(burst_goal > 3 * 72, "{label}: burst flywheel acceleration");

        let mut prev = list.scroll;
        let mut last_delta = 0;
        let mut ticks = 0usize;
        loop {
            let (moved, animating) = list.tick_scroller(now, step);
            if moved {
                assert!(list.scroll >= prev, "{label}: burst moved backwards");
                last_delta = list.scroll - prev;
                prev = list.scroll;
            }
            if !animating {
                break;
            }
            now = if moved {
                now + VSYNC_NS
            } else {
                list.scroll_deadline(now, false)
                    .expect("animating burst without frame callback must schedule a deadline")
            };
            ticks += 1;
            assert!(ticks < 120, "{label}: short burst failed to settle");
        }

        assert_eq!(list.scroll, burst_goal, "{label}: reached burst goal");
        // The final settle frame must not snap by a large fractional-step remainder.
        assert!(
            last_delta <= 4,
            "{label}: tail snap jump too large on settle (last_delta={last_delta}, step={step})"
        );
        assert_eq!(
            list.scroll_deadline(now, false),
            None,
            "{label}: idle after burst"
        );
        let (late_moved, late_animating) = list.tick_scroller(now + 1_000 * MS, step);
        assert!(
            !late_moved && !late_animating && list.scroll == burst_goal,
            "{label}: delayed jump after burst settled"
        );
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
    while let Some(next) = list.scroll_deadline(now, false) {
        now = next;
        let (_, animating) = list.tick_scroller(now, 1);
        if !animating {
            break;
        }
    }
    assert!(list.scroll > before, "touchpad fling must coast forward");
    assert_eq!(list.scroll_deadline(now, false), None);
}

#[test]
fn deleting_zip_preserves_non_default_sort_equal_keys_settled_sizes_and_viewport() {
    // Populated folder with directories (whose sizes later arrive in-place),
    // multiple files with equal sort keys (size and modified timestamp), and a ZIP.
    let sort = Sort {
        column: Column::Size,
        descending: true,
        folders_first: true,
    };
    let mut entries = Entries::default();
    let dir_a = entries.push("AlphaDir".as_ref(), Kind::Directory).unwrap();
    let dir_b = entries.push("BetaDir".as_ref(), Kind::Directory).unwrap();
    entries.set_metadata(dir_a, 0, Some(100));
    entries.set_metadata(dir_b, 0, Some(100));
    entries.set_directory_size(dir_a, Some(1_000));
    entries.set_directory_size(dir_b, Some(500));

    for i in 0..80 {
        let name = if i == 35 {
            "archive.zip".to_owned()
        } else {
            format!("tied-{i:02}.dat")
        };
        let id = entries.push(name.as_ref(), Kind::File).unwrap();
        let size = if i < 20 {
            9_000
        } else if i < 60 {
            4_096
        } else {
            512
        };
        entries.set_metadata(id, size, Some(500));
    }
    entries.view(sort, false, "");

    // Simulate settled size-sorted listing receiving a late folder size in place
    // (which invalidates `entries.sort` for future explicit sorts, but must NOT
    // reorder the list when a ZIP is deleted).
    entries.set_directory_size_in_place(dir_b, Some(50_000));

    let layout = Layout::initial(Size::new(1240, 780), 200, Default::default(), None, None);
    let mut list = List {
        entries,
        ..Default::default()
    };

    // Scroll down to a mid-list viewport and focus a remaining row near the ZIP.
    let max_before = layout.max_scroll(list.entries.visible().len());
    assert!(max_before > 300, "folder must be scrollable");
    list.scroll = 300;
    list.sync_scroller(layout);

    let zip_id = list.entries.find("archive.zip".as_ref()).unwrap();
    let before_order: Vec<_> = list.entries.visible().to_vec();
    let expected_after: Vec<_> = before_order
        .iter()
        .copied()
        .filter(|&id| id != zip_id)
        .collect();
    let zip_pos = before_order.iter().position(|&id| id == zip_id).unwrap();
    let focus_row = zip_pos + 1;
    let focus_id = before_order[focus_row];
    list.cursor = Some(focus_row);
    list.anchor = Some(focus_row);

    // Delete the ZIP in place and finish removal (same path as pure-deletion update_metadata).
    let focus = Focus::capture(&list);
    list.entries.remove(zip_id);
    list.finish_removal(layout, focus);

    assert_eq!(
        list.entries.visible(),
        expected_after.as_slice(),
        "deleting a ZIP must remove only that row and keep exact relative order"
    );
    assert_eq!(
        list.scroll, 300,
        "viewport scroll position must be preserved when still within range"
    );
    assert_eq!(
        list.cursor
            .and_then(|row| list.entries.visible().get(row).copied()),
        Some(focus_id),
        "focus must stay on the same remaining entry"
    );

    // Also verify bottom-of-list deletion clamps cleanly without jumping to 0.
    let max_now = layout.max_scroll(list.entries.visible().len());
    list.scroll = max_now;
    let last_id = *list.entries.visible().last().unwrap();
    let focus = Focus::capture(&list);
    list.entries.remove(last_id);
    list.finish_removal(layout, focus);
    let expected_max = layout.max_scroll(list.entries.visible().len());
    assert_eq!(list.scroll, expected_max);
    assert!(list.scroll > 0);
}

#[test]
fn sort_key_changed_only_reorders_on_kind_or_active_column_change() {
    use crate::app::filter::sort_key_changed;
    use files_ops::listing::Metadata;

    let mut entries = Entries::default();
    let file = entries.push("a.zip".as_ref(), Kind::File).unwrap();
    let dir = entries.push("sub".as_ref(), Kind::Directory).unwrap();
    entries.set_metadata(file, 4_096, Some(500));
    entries.set_metadata(dir, 0, Some(500));

    let changed = |id, data: &Metadata, col| sort_key_changed(&entries, id, data, col, true);
    let same_file = Metadata {
        size: 4_096,
        modified: Some(500),
        kind: Kind::File,
    };
    assert!(!changed(file, &same_file, Column::Size));
    assert!(!changed(file, &same_file, Column::Modified));
    assert!(!changed(file, &same_file, Column::Name));
    assert!(!changed(file, &same_file, Column::Type));

    // Directory size is measured by folder_sizes, not stat, so stat size never triggers Size reorder.
    let dir_stat = Metadata {
        size: 8_192,
        modified: Some(500),
        kind: Kind::Directory,
    };
    assert!(!changed(dir, &dir_stat, Column::Size));

    let resized = Metadata {
        size: 8_192,
        ..same_file
    };
    assert!(changed(file, &resized, Column::Size));
    assert!(!changed(file, &resized, Column::Modified));

    let touched = Metadata {
        modified: Some(600),
        ..same_file
    };
    assert!(changed(file, &touched, Column::Modified));
    assert!(!changed(file, &touched, Column::Size));
}
