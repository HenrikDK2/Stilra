//! Which stress modes write only a coverage table.

/// Whether `args` select a mode (desktop, focus, hidden-workspace) that writes only a coverage
/// table: no CPU, lag, PSS or switch hits, so a measurement batch gets nothing from it.
pub(crate) fn probe_only(args: &[String]) -> bool {
    args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--desktop-only" | "--focus-only" | "--hidden-workspace" | "--startup"
        )
    }) || args
        .windows(2)
        .any(|w| w[0] == "--only" && matches!(w[1].as_str(), "desktop" | "focus"))
}
