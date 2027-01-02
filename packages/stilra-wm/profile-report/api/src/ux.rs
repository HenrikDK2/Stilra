//! The requests whose time to a presented frame the frame reporter measures.

/// `ux-request` kinds: the first argument of the instant the wm records when a request arrives.
/// A kind in `NEW_SURFACE` ends at the first presented frame of a surface created after the
/// request; any other ends at the first presented frame after it. Files, portal and
/// notification are derived from app ids (no request), greeter and login are recorded by the
/// session that owns them.
pub const LAUNCHER: u64 = 1;
pub const WORKSPACE_SWITCH: u64 = 5;
pub const RESUME: u64 = 8;
pub const VT_SWITCH: u64 = 9;
pub const OUTPUT_HOTPLUG: u64 = 10;
pub const MODE_CHANGE: u64 = 11;

/// Records the request that starts a span, for the reporter to pair with a presented frame.
#[inline]
pub fn request(kind: u64) {
    stilra_trace::profile::instant!("ux-request", [kind, 0, 0, 0]);
}
