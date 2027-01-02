//! Fail when a journey samples the screen without waiting for the apps to settle outside
//! the allowlist.
//!
//! `Journey::frame`, `shot` and `until_frame` sample only once no app thread works, so a
//! case never reads a frame an app is still loading into. `frame_unsettled`,
//! `until_frame_unsettled` and `frames_unsettled` (with a reason) skip that wait for
//! cases that check an unsettled state on purpose; reading the fixture's frame directly bypasses it. Files
//! doing either must be listed in tools/scripts/checks/baselines/unsettled-frame-allowlist;
//! listed files that no longer match must leave the list.

use super::allowlist::Allowlist;
use crate::common::finish;
use std::process::ExitCode;

const ALLOWLIST: Allowlist = Allowlist {
    list: "tools/scripts/checks/baselines/unsettled-frame-allowlist",
    pattern: r"frames?_unsettled\(|Control::frame\(|Fixture::frame\(|fixture\.frame\(\)",
    needles: &[
        "frame_unsettled(",
        "frames_unsettled(",
        "Control::frame(",
        "Fixture::frame(",
        "fixture.frame()",
    ],
    exempt: &[
        ":!libs/support/journey/src/journey.rs",
        ":!libs/support/journey/src/journey/settle.rs",
        ":!packages/stilra-wm/journey/src/testing/**",
        // The journey-wm host forwards a client's already settled `Journey::frame`.
        ":!packages/stilra-wm/journey/src/host.rs",
    ],
    rule: "unsettled-frame",
    problem: "samples the screen before the apps settle",
    fix: "use Journey::frame, shot or until_frame",
    stale: "no longer samples unsettled frames",
};

pub fn run(_args: &[String]) -> ExitCode {
    finish(ALLOWLIST.check())
}
