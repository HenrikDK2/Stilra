//! The `--dry-run` report of a discovered connector. A live re-plan never prints.
use super::{hz, vrr};
use stilra_display::Capabilities;
use stilra_sys_display::drm::Mode;

pub(super) fn print_mode(
    node: &std::path::Path,
    name: &str,
    mode: &Mode,
    vrr: &vrr::Plan,
    caps: Option<&Capabilities>,
) {
    println!(
        "{} {name} {}x{}@{:.2}",
        node.display(),
        mode.hdisplay,
        mode.vdisplay,
        hz(mode)
    );
    vrr.print();

    if let Some(range) = caps.and_then(|caps| caps.vrr.as_ref()) {
        println!(
            "EDID VRR range {}–{} Hz",
            range.value.min_hz, range.value.max_hz
        );
    }
}
