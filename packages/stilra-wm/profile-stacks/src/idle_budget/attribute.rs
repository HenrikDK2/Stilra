//! Joins the CPU sampler's stacks into `process-cpu` findings, so a hot process names
//! the function and thread that burn its CPU instead of asking for another capture.

use crate::json::Value;
use crate::py::str_of;

/// Share of sampled CPU below which the hottest function is not called the cause.
const DOMINANT_SHARE: f64 = 20.0;

/// Adds the sampled hot function, its thread and its share to every `process-cpu`
/// finding whose process the sampler covered; sets the function as the entry.
pub fn attribute_findings(findings: &mut Value, budget: &Value, routes: &Value) {
    let Some(findings) = findings.as_list_mut() else {
        return;
    };

    for finding in findings.iter_mut() {
        if finding["rule"].s() != "process-cpu" {
            continue;
        }

        let pid = finding["culprit"]["pid"].clone();
        let Some(cpu) = budget["cpu"]
            .items()
            .iter()
            .find(|cpu| cpu["pid"] == pid && cpu["samples"].truthy())
        else {
            continue;
        };
        let Some((cause, entry, fix)) = describe(cpu) else {
            continue;
        };

        let mut symptom = format!("{}; {cause}", finding["symptom"].s());

        // Copy work of the shm path: the wm says why the GPU did not take those commits.
        if entry.contains("shm")
            && let Some(routes) = super::shm_routes::sentence(routes)
        {
            symptom = format!("{symptom}; {routes}");
        }

        if let Some(dict) = finding.as_dict_mut() {
            dict.insert("symptom", symptom);
            dict.insert("entries", vec![entry]);
            dict.insert("fix", fix);
        }
    }
}

/// `(symptom tail, entry, fix)` for the hottest sampled function of one process.
fn describe(cpu: &Value) -> Option<(String, String, String)> {
    let sampled = cpu["cpu_s"].f();
    let top = cpu["top"].items().first()?;
    let function = str_of(&top["function"]);
    let share = 100.0 * top["self_cpu_s"].f() / sampled.max(f64::EPSILON);
    let thread = cpu["by_source"]
        .items()
        .iter()
        .find(|source| {
            source["top"]
                .items()
                .iter()
                .any(|row| row["function"] == top["function"])
        })
        .map_or_else(
            || "unknown source".to_owned(),
            |source| str_of(&source["source"]),
        );
    let cause = format!(
        "hottest sampled: {function} {:.2} s self = {share:.0}% of {sampled:.2} s sampled, \
         on {thread}",
        top["self_cpu_s"].f()
    );

    if top.has("line") && !top["line"].truthy() {
        let caller = top["called_from"].as_str().filter(|name| !name.is_empty());
        return Some((
            format!("{cause}. Symbol lacks line evidence and may be approximate"),
            caller.unwrap_or("unresolved").to_owned(),
            "Verify matching symbols and inspect the caller before attributing cost to the sampled name.".into(),
        ));
    }
    let fix = if share >= DOMINANT_SHARE {
        format!(
            "Cut the work of {} or the path that calls it on {thread}; sampled CPU below the \
             process total is kernel or unsampled time.",
            short(&function)
        )
    } else {
        "No single function dominates: read the CPU sampler's per-source rows under Idle \
         budget."
            .to_owned()
    };

    Some((cause, entry(&function), fix))
}

/// `crate::module::function` as an entry: `module.rs::function` for the wm crate, with
/// the crate's source root for others; generic or method names stay as sampled.
fn entry(function: &str) -> String {
    if function.starts_with('<') || function.contains(['{', ' ']) {
        return function.to_owned();
    }

    let parts: Vec<&str> = function.split("::").collect();

    match parts.as_slice() {
        [krate, modules @ .., name] if !modules.is_empty() => {
            let path = format!("{}.rs::{name}", modules.join("/"));

            if *krate == "wm" {
                path
            } else {
                let dir = krate.replace('_', "-");
                let dir = dir.strip_prefix("wm-").unwrap_or(&dir);
                format!("{dir}/src/{path}")
            }
        }
        _ => function.to_owned(),
    }
}

/// Last two path segments of a sampled function name.
fn short(function: &str) -> String {
    let parts: Vec<&str> = function.rsplitn(3, "::").collect();

    match parts.as_slice() {
        [name, module, _] | [name, module] => format!("{module}::{name}"),
        _ => function.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;
    use crate::json;

    #[test]
    fn a_hot_process_names_its_sampled_function_and_thread() {
        let mut findings = json::parse(
            br#"[{"rule": "process-cpu", "symptom": "wm (7) used 42% of a core",
                "culprit": {"pid": 7}, "entries": [], "fix": "record --perf"},
               {"rule": "idle-wakeups", "symptom": "x", "culprit": {"pid": 7}}]"#,
        )
        .unwrap();
        let budget = json::parse(
            br#"{"cpu": [{"pid": 7, "samples": 1100, "cpu_s": 5.5,
                "top": [{"function": "wm_buffer::shm::rows::diff", "self_cpu_s": 3.8}],
                "by_source": [
                  {"source": "thread .wm-wrapped", "cpu_s": 1.4,
                   "top": [{"function": "wm::run::run"}]},
                  {"source": "thread wm-shm-copy", "cpu_s": 3.9,
                   "top": [{"function": "wm_buffer::shm::rows::diff"}]}]}]}"#,
        )
        .unwrap();

        attribute_findings(&mut findings, &budget, &Value::Null);

        let hot = &findings.items()[0];
        assert!(
            hot["symptom"]
                .s()
                .contains("rows::diff 3.80 s self = 69% of 5.50 s")
        );
        assert!(hot["symptom"].s().ends_with("on thread wm-shm-copy"));
        assert_eq!(
            hot["entries"].items()[0].s(),
            "buffer/src/shm/rows.rs::diff"
        );
        assert!(hot["fix"].s().starts_with("Cut the work of rows::diff"));
        assert_eq!(findings.items()[1]["symptom"].s(), "x");
    }

    #[test]
    fn entries_follow_the_crate_source_root() {
        assert_eq!(entry("wm_gpu::lib::upload"), "gpu/src/lib.rs::upload");
        assert_eq!(
            entry("<wm::state::State>::apply"),
            "<wm::state::State>::apply"
        );
        assert_eq!(entry("memcpy"), "memcpy");
    }
}
