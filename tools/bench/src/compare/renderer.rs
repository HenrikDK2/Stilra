//! Report which renderer a scenario run really used and fail when a requested one did not
//! apply (port of `report` of scripts/bench/bench_renderer.py).

use crate::stage::renderer_log::Seen;
use std::collections::BTreeSet;

/// A Python list of strings, as `repr` prints it.
fn quoted(names: &BTreeSet<String>) -> String {
    let items: Vec<String> = names.iter().map(|name| format!("'{name}'")).collect();

    format!("[{}]", items.join(", "))
}

/// The renderer line of the report and, when a requested renderer did not apply, the failure.
pub fn line(requested: Option<&str>, seen: &[Seen]) -> (String, Option<String>) {
    let flags: BTreeSet<Option<String>> = seen.iter().map(|(flag, _)| flag.clone()).collect();
    let logged: BTreeSet<String> = seen.iter().filter_map(|(_, name)| name.clone()).collect();
    let mut used: BTreeSet<String> = logged.clone();
    used.extend(flags.iter().flatten().cloned());

    let used = if used.is_empty() {
        "unknown".to_owned()
    } else {
        used.into_iter().collect::<Vec<_>>().join(", ")
    };

    let note = if logged.is_empty() {
        " (compositor log named no renderer; command-line flag only)"
    } else {
        ""
    };
    let text = format!(
        "renderer: requested {}, used {used} in {} sessions{note}",
        requested.unwrap_or("default"),
        seen.len()
    );
    let Some(wanted) = requested else {
        return (text, None);
    };

    let only_wanted = |names: &BTreeSet<String>| names.len() == 1 && names.contains(wanted);
    let flag_names: BTreeSet<String> = flags
        .iter()
        .map(|flag| flag.clone().unwrap_or_else(|| "None".to_owned()))
        .collect();

    if only_wanted(&flag_names) && (logged.is_empty() || only_wanted(&logged)) {
        return (text, None);
    }

    let seen_logged = if logged.is_empty() {
        "nothing".to_owned()
    } else {
        quoted(&logged)
    };
    let failure = format!(
        "renderer {wanted} did not take effect: wm flags {}, logged {seen_logged}. \
         Pass --renderer {wanted} to bench-ab; the sandbox may drop WM_BENCH_RENDERER.",
        quoted(&flag_names)
    );

    (text, Some(failure))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(flag: Option<&str>, logged: Option<&str>) -> Seen {
        (flag.map(str::to_owned), logged.map(str::to_owned))
    }

    #[test]
    fn matching_renderer_reports_without_failure() {
        let seen = [
            session(Some("vulkan"), Some("vulkan")),
            session(Some("vulkan"), Some("vulkan")),
        ];

        assert_eq!(
            line(Some("vulkan"), &seen),
            (
                "renderer: requested vulkan, used vulkan in 2 sessions".to_owned(),
                None
            )
        );
    }

    #[test]
    fn missing_log_is_noted_and_unrequested_never_fails() {
        let seen = [session(Some("software"), None)];

        assert_eq!(
            line(None, &seen),
            (
                "renderer: requested default, used software in 1 sessions (compositor log \
                 named no renderer; command-line flag only)"
                    .to_owned(),
                None
            )
        );
        assert!(line(None, &[]).0.contains("used unknown in 0 sessions"));
    }

    #[test]
    fn dropped_flag_fails_with_the_python_message() {
        let seen = [session(None, Some("software"))];
        let (_, failure) = line(Some("vulkan"), &seen);

        assert_eq!(
            failure.as_deref(),
            Some(
                "renderer vulkan did not take effect: wm flags ['None'], logged ['software']. \
                 Pass --renderer vulkan to bench-ab; the sandbox may drop WM_BENCH_RENDERER."
            )
        );
    }
}
