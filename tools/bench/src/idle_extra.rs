//! bench-idle scenarios with their own phases and tables (not `idle_load::Load` mixes). Each entry
//! names a module's modes, header, run (plain rows and the profiled row), table and evidence;
//! limits are checked and written like the `Load` scenarios (`idle_report`).

use crate::common::Result;
use crate::idle_run::Run;
use crate::{idle_notify, idle_roundtrip};
use std::path::Path;

pub type Rows = Result<(Vec<Run>, Run)>;

pub struct Extra {
    pub name: &'static str,
    pub modes: &'static [&'static str],
    pub header: &'static str,
    pub run: fn(&Path, &str, usize, f64, &Path) -> Rows,
    pub table: fn(&str, &[Run]) -> String,
    pub evidence: fn(&str, &Run) -> Vec<String>,
}

pub const EXTRA: [Extra; 2] = [
    Extra {
        name: "workspace-roundtrip",
        modes: &idle_roundtrip::MODES,
        header: idle_roundtrip::HEADER,
        run: idle_roundtrip::run,
        table: idle_roundtrip::table,
        evidence: idle_roundtrip::evidence,
    },
    Extra {
        name: "notification",
        modes: &idle_notify::MODES,
        header: idle_notify::HEADER,
        run: idle_notify::run,
        table: idle_notify::table,
        evidence: idle_notify::evidence,
    },
];
