//! Bounded, inclusive wall-time diagnostics for the sequential source checks.
//!
//! Rows carry only fixed labels, so no argument, path or environment value can leak, and a failing
//! output stream or clock never changes a check's result or replaces its error.

use crate::common::Result;
use crate::common::json::Json;
use std::cell::RefCell;
use std::io::Write;
use std::time::Instant;

const PHASES: &[&str] = &[
    "source-checks",
    "snapshot",
    "cases",
    "identity-evaluation",
    "identity-assertions",
    "tool-realization",
    "cargo-graphs",
    "graph-setup",
    "materialize",
    "post-patch",
    "metadata",
    "source-bytes",
    "tree-original",
    "tree-filtered",
    "graph-assertions",
    "lockfile-bytes",
    "poison-target",
    "component-cleanup",
];
pub const PACKAGES: &[&str] = &[
    "compositor",
    "wallpaper",
    "portal",
    "panel",
    "notifications",
    "lock",
    "osd",
    "files",
    "greeter",
    "polkit",
    "screenshot",
    "image-viewer",
    "stilra-task-manager",
    "stilra-profile",
    "stilra-seek",
    "stilra-samba-admin",
    "stilra-share-guard",
    "stilra-zerotier-import",
    "stilra-vmtest",
];
const EXTRA_COMPONENTS: &[&str] = &["all", "original"];

struct Row {
    phase: &'static str,
    component: &'static str,
    parent: Option<&'static str>,
    includes_children: bool,
}

pub struct Timer {
    active: Vec<Row>,
    out: Box<dyn Write>,
}

/// A known label, else "other".
fn label(known: impl Iterator<Item = &'static str>, value: &str) -> &'static str {
    known
        .into_iter()
        .find(|name| *name == value)
        .unwrap_or("other")
}

impl Timer {
    pub fn new(out: Box<dyn Write>) -> Self {
        Self {
            active: Vec::new(),
            out,
        }
    }

    pub fn enter(&mut self, phase: &str, component: &str) -> Instant {
        let components = PACKAGES.iter().chain(EXTRA_COMPONENTS).copied();
        let row = Row {
            phase: label(PHASES.iter().copied(), phase),
            component: label(components, component),
            parent: self.active.last().map(|parent| parent.phase),
            includes_children: false,
        };

        if let Some(parent) = self.active.last_mut() {
            parent.includes_children = true;
        }

        self.active.push(row);

        Instant::now()
    }

    pub fn leave(&mut self, started: Instant, success: bool) {
        self.finish(started.elapsed().as_secs_f64(), success);
    }

    pub fn finish(&mut self, seconds: f64, success: bool) {
        let Some(row) = self.active.pop() else { return };
        let json = Json::Obj(vec![
            ("phase".into(), Json::Str(row.phase.into())),
            ("component".into(), Json::Str(row.component.into())),
            (
                "parent".into(),
                row.parent.map_or(Json::Null, |p| Json::Str(p.into())),
            ),
            (
                "includes_children".into(),
                Json::Bool(row.includes_children),
            ),
            ("seconds".into(), Json::Num(seconds)),
            ("success".into(), Json::Bool(success)),
        ]);

        // Diagnostic failures must not change a check's result or replace its error.
        let _ = writeln!(self.out, "package-source-timing: {}", json.write());
        let _ = self.out.flush();
    }
}

thread_local! {
    static TIMER: RefCell<Timer> = RefCell::new(Timer::new(Box::new(std::io::stdout())));
}

struct Leave {
    started: Instant,
    success: bool,
}

impl Drop for Leave {
    fn drop(&mut self) {
        TIMER.with(|timer| timer.borrow_mut().leave(self.started, self.success));
    }
}

/// Run `body` as one timed phase; the row is emitted when it ends, even by panic.
pub fn phase<T>(name: &str, component: &str, body: impl FnOnce() -> Result<T>) -> Result<T> {
    let started = TIMER.with(|timer| timer.borrow_mut().enter(name, component));
    let mut guard = Leave {
        started,
        success: false,
    };
    let result = body();
    guard.success = result.is_ok();

    result
}
