use super::*;

#[test]
fn records_preserve_chronological_order_and_wrap_cleanly() {
    let _guard = test_lock();
    clear();
    assert!(!has_entries());
    assert!(snapshot().is_empty());
    assert!(format_tail().is_empty());

    let total = (CAPACITY as u64) + 25;
    for index in 0..total {
        record("kms", "flip", index, index * 10, "ok");
    }

    assert!(has_entries());
    let entries = snapshot();
    assert_eq!(entries.len(), CAPACITY);
    assert_eq!(entries[0].id, 25);
    assert_eq!(entries[CAPACITY - 1].id, total - 1);
    assert!(entries.windows(2).all(|pair| pair[0].id + 1 == pair[1].id));
}

#[test]
fn utf8_truncation_and_newline_sanitization_are_safe() {
    let _guard = test_lock();
    clear();

    let long_utf8 = "🦀".repeat(30);
    record("input", "key\ncheck", 7, 9, &long_utf8);
    record("app", "open", 8, 0, "line1\nline2\rline3\tcol");

    let entries = snapshot();
    assert_eq!(entries.len(), 2);
    assert!(entries[0].detail.len() <= DETAIL_CAP);
    assert!(entries[0].detail.chars().all(|ch| ch == '🦀'));

    let tail = format_tail();
    assert_eq!(tail.lines().count(), 2);
    assert!(tail.contains("detail=line1\\nline2\\rline3 col"));

    let inline = format_inline_tail(1);
    assert!(!inline.contains('\n'));
    assert!(inline.contains("id=8"));
    assert!(!inline.contains("id=7"));
}

#[test]
fn concurrent_writers_and_snapshots_never_tear_entries() {
    let _guard = test_lock();
    clear();

    std::thread::scope(|scope| {
        for thread_id in 0..4u64 {
            scope.spawn(move || {
                for step in 0..200u64 {
                    let id = thread_id * 1000 + step;
                    record("wm", "dispatch", id, id ^ 0x5a5a, "concurrent");
                }
            });
        }

        for _ in 0..32 {
            let entries = snapshot();
            for entry in &entries {
                assert_eq!(entry.category, "wm");
                assert_eq!(entry.op, "dispatch");
                assert_eq!(entry.value, entry.id ^ 0x5a5a);
                assert_eq!(entry.detail, "concurrent");
            }
        }
    });

    let final_entries = snapshot();
    assert!(!final_entries.is_empty());
    assert!(final_entries.len() <= CAPACITY);
    for entry in &final_entries {
        assert_eq!(entry.value, entry.id ^ 0x5a5a);
    }
}

#[test]
fn format_projected_tail_keeps_newest_suffix_in_chronological_order() {
    let _guard = test_lock();
    clear();

    for id in 0..10u64 {
        record("kms", "flip", id, id * 2, "secret-path");
    }

    let full = format_projected_tail(usize::MAX, |entry| {
        entry.detail = "redacted".into();
    });
    let full_lines: Vec<&str> = full.lines().collect();
    assert_eq!(full_lines.len(), 10);

    // Budget sized to hold exactly the 3 newest projected lines (id=7, 8, 9).
    let newest_three: usize = full_lines[7..].iter().map(|line| line.len() + 1).sum();
    let capped = format_projected_tail(newest_three, |entry| {
        entry.detail = "redacted".into();
    });
    assert!(capped.len() <= newest_three);

    let kept: Vec<&str> = capped.lines().collect();
    assert_eq!(kept, &full_lines[7..]);
    assert!(kept[0].contains("id=7 "));
    assert!(kept[1].contains("id=8 "));
    assert!(kept[2].contains("id=9 "));
    assert!(kept.iter().all(|line| line.contains("detail=redacted")));
    assert!(!capped.contains("secret-path"));
    assert!(format_projected_tail(0, |_| {}).is_empty());
    assert!(format_projected_tail(8, |_| {}).is_empty());
}
