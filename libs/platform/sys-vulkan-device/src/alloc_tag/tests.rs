#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn alloc_and_free_balance_per_category() {
    let ledger = Ledger::new();
    ledger.record(1, Category::Scanout, 100, 256);
    ledger.record(2, Category::Staging, 40, 64);
    ledger.record(3, Category::Staging, 2, 8);
    let (tags, total) = ledger.tallies();
    assert_eq!(tags[Category::Scanout as usize].live_bytes, 100);
    assert_eq!(tags[Category::Staging as usize].live_bytes, 42);
    assert_eq!((total.live_bytes, total.live_allocations), (142, 3));
    ledger.release(2);
    ledger.release(2);
    let (tags, total) = ledger.tallies();
    assert_eq!(tags[Category::Staging as usize].live_bytes, 2);
    assert_eq!(total.live_bytes, 102);
    ledger.release(1);
    ledger.release(3);
    let (tags, total) = ledger.tallies();
    assert!(tags.iter().all(|tally| tally.live_bytes == 0));
    assert_eq!((total.live_bytes, total.live_allocations), (0, 0));
}

#[test]
fn peak_allocations_and_alignment_survive_frees() {
    let ledger = Ledger::new();
    ledger.record(1, Category::RenderTargets, 300, 4096);
    ledger.record(2, Category::RenderTargets, 200, 256);
    ledger.release(1);
    let (tags, total) = ledger.tallies();
    let targets = tags[Category::RenderTargets as usize];
    assert_eq!(targets.live_bytes, 200);
    assert_eq!(targets.peak_bytes, 500);
    assert_eq!((targets.allocations, targets.live_allocations), (2, 1));
    assert_eq!(targets.max_alignment, 4096);
    assert_eq!((total.peak_bytes, total.allocations), (500, 2));
}

#[test]
fn reset_measures_peak_growth_above_the_start() {
    let ledger = Ledger::new();
    ledger.record(1, Category::Scanout, 1000, 8);
    ledger.reset_peak();
    assert_eq!(ledger.peak_growth(), 0);
    ledger.record(2, Category::Staging, 70, 8);
    ledger.record(3, Category::Staging, 30, 8);
    ledger.release(2);
    assert_eq!(ledger.peak_growth(), 100);
    ledger.release(3);
    assert_eq!(ledger.peak_growth(), 100);
    ledger.reset_peak();
    assert_eq!(ledger.peak_growth(), 0);
}

#[test]
fn reused_handles_and_null_are_accounted_once() {
    let ledger = Ledger::new();
    ledger.record(0, Category::Other, 9, 1);
    ledger.record(7, Category::ClientImport, 5, 1);
    ledger.release(7);
    ledger.record(7, Category::ShmUpload, 6, 1);
    let (tags, total) = ledger.tallies();
    assert_eq!(tags[Category::ClientImport as usize].live_bytes, 0);
    assert_eq!(tags[Category::ShmUpload as usize].live_bytes, 6);
    assert_eq!(tags[Category::Other as usize].allocations, 0);
    assert_eq!(total.allocations, 2);
}

#[test]
fn sim_json_marks_simulated_and_lists_every_tag() {
    let mut out = Vec::new();
    write_sim_json(&mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(
        text.starts_with(r#""sim":{"simulated":true,"live_bytes":"#),
        "{text}"
    );
    for category in Category::ALL {
        assert!(text.contains(&format!(r#""{}":{{"live_bytes":"#, category.key())));
    }
    assert!(text.ends_with("}}}"));
}

#[test]
fn a_reused_handle_keeps_both_allocations_until_each_is_freed() {
    let ledger = Ledger::new();
    let [first, second, ..] = Category::ALL;
    ledger.record(7, first, 64, 16);
    ledger.record(7, second, 256, 16);
    assert_eq!(ledger.tallies().1.live_bytes, 320);

    ledger.release(7);
    ledger.release(7);

    let (tags, total) = ledger.tallies();
    assert_eq!((total.live_bytes, total.live_allocations), (0, 0));
    assert!(tags.iter().all(|tally| tally.live_bytes == 0));
}
