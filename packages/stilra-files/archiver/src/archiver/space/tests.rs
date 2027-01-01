#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::{cell::Cell, process::Command, sync::atomic::Ordering};

use super::*;
use crate::archiver;
use files_transfer::Progress;

#[test]
fn known_limit_is_strict_and_keeps_the_first_exceeded_sample() {
    let mut budget = Budget::new(100, Some(10));
    budget.observe(110);
    assert!(budget.check().is_ok());
    budget.observe(90);
    assert!(budget.check().is_ok());
    budget.observe(89);
    assert!(budget.check().is_err());
    budget.observe(110);
    assert!(budget.check().is_err());
}

#[test]
fn unknown_limit_preserves_the_reserve_and_minimum_allowance() {
    let start = FREE_SPACE_RESERVE + 2 * LISTING_SLACK;
    let mut budget = Budget::new(start, None);
    budget.observe(FREE_SPACE_RESERVE);
    assert!(budget.check().is_ok());
    budget.observe(FREE_SPACE_RESERVE - 1);
    assert!(budget.check().is_err());

    let mut low = Budget::new(2 * LISTING_SLACK, None);
    low.observe(LISTING_SLACK);
    assert!(low.check().is_ok());
    low.observe(LISTING_SLACK - 1);
    assert!(low.check().is_err());
}

#[test]
fn space_abort_leaves_progress_and_its_child_reusable() {
    let progress = Progress::default();
    let available = Cell::new(100);
    let mut budget = Budget::new(available.get(), Some(10));
    let mut command = Command::new("sh");
    command.args(["-c", "printf 'ready\\n'; sleep 5"]);
    let error = archiver::try_run(
        &progress.child,
        command,
        |line| {
            assert_eq!(line, b"ready");
            available.set(89);
            Ok(())
        },
        || {
            budget.observe(available.get());
            budget.check()
        },
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "The archive expands past the free space");
    assert!(!progress.cancel.load(Ordering::Relaxed));
    let mut next = Command::new("sh");
    next.args(["-c", "printf 'retry\\n'"]);
    let mut lines = Vec::new();
    archiver::run(&progress.child, next, |line| lines.push(line.to_vec())).unwrap();
    assert_eq!(lines, [b"retry".to_vec()]);
}
