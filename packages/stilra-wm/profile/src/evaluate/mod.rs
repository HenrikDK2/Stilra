//! Diagnosis evaluation as `cargo test`: span source
//! map, token constants, gate bits, documented thresholds, commit summaries and the
//! defect corpus. Each test collects every failure of its group and lists them as `FAIL` lines.

#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

mod case_table;
mod cases;
mod corpus;
mod corpus_rows;
mod emitter;
mod run_case;
mod rust_text;
mod span_map;
mod thresholds;
mod tokens;

use std::fs;
use std::path::{Path, PathBuf};

/// Repository root (the crate lives at `packages/stilra-wm/profile`).
fn root() -> PathBuf {
    let raw = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");

    fs::canonicalize(&raw).unwrap_or(raw)
}

/// File text, invalid UTF-8 replaced; empty if unreadable.
fn read_lossy(path: &Path) -> String {
    fs::read(path).map_or_else(
        |_| String::new(),
        |bytes| String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// Fail with every collected error of `group`, one `FAIL` line each.
fn verdict(group: &str, errors: &[String]) {
    let lines: Vec<String> = errors.iter().map(|error| format!("FAIL {error}")).collect();

    assert!(
        errors.is_empty(),
        "{group}: {} failure(s)\n{}",
        errors.len(),
        lines.join("\n")
    );
}
