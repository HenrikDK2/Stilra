//! Fail when a session-crate source reads real time outside the allowlist.
//!
//! Journeys on the virtual clock (the Rust journey harness) advance only time read through
//! stilra-sys monotonic_ns and Timer. `Instant::now` or `thread::sleep` in code that runs in a
//! journey session keeps real time and stalls or races a skip, so new callers must use the
//! stilra-sys clock or be listed in tools/scripts/checks/baselines/vclock-time-allowlist. Listed files that no
//! longer match must leave the list.

use super::allowlist::Allowlist;
use crate::common::finish;
use std::process::ExitCode;

const ALLOWLIST: Allowlist = Allowlist {
    list: "tools/scripts/checks/baselines/vclock-time-allowlist",
    pattern: "Instant::now|thread::sleep",
    needles: &["Instant::now", "thread::sleep"],
    exempt: &[
        ":!**/tests/**",
        ":!**/benches/**",
        ":!**/examples/**",
        ":!**/*test*.rs",
    ],
    rule: "real-time-read",
    problem: "reads real time (Instant::now|thread::sleep)",
    fix: "use stilra-sys monotonic_ns or Timer",
    stale: "no longer reads real time",
};

pub fn run(_args: &[String]) -> ExitCode {
    finish(ALLOWLIST.check())
}
