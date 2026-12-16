//! Why large shm commits were copied on the CPU instead of by the GPU from the
//! client's pages: the wm's `shm-route` instants (`state/shm_gpu.rs::route`), per surface.

use crate::json::Value;
use crate::obj;
use std::collections::HashMap;

/// Surfaces whose applied commits copied on the CPU fewer times than this are left out.
const MIN_CPU_COMMITS: i64 = 10;

/// Name of a `shm-route` arg2 code (`render/gpu/shm_holds/miss.rs::Miss`).
pub fn reason(code: i64) -> &'static str {
    match code {
        0 => "held for the GPU copy",
        1 => "too small or ten-bit",
        2 => "first commit of its buffer",
        3 => "client or total pin limit",
        4 => "import rate limit",
        5 => "import refused by the kernel or device (see wm.log)",
        6 => "buffer has unwritten pages (retried with backoff)",
        7 => "layout or size over the udmabuf limit",
        8 => "direct scanout or no deadline timer",
        9 => "commit damaged nothing",
        10 => "outputs off or a client buffer scanned out",
        11 => "copied off the loop already (decided at prepare)",
        _ => "unknown reason",
    }
}

/// Per surface: applied commits, how many the GPU copied, buffer bytes, and CPU-copy
/// reasons of both stages, largest first. Surfaces that are mostly held are omitted.
pub fn summarize(routes: &[crate::events::Event], commits: &[crate::events::Event]) -> Value {
    // (surface, applied, held, bytes, [(stage, code, count)])
    type Row = (i64, i64, i64, i64, Vec<(i64, i64, i64)>);
    let mut rows: Vec<Row> = Vec::new();
    let mut index: HashMap<i64, usize> = HashMap::new();

    for event in routes {
        let args = &event["args"];
        let (surface, stage, code) = (args["arg0"].i(), args["arg1"].i(), args["arg2"].i());

        let at = *index.entry(surface).or_insert_with(|| {
            rows.push((surface, 0, 0, 0, Vec::new()));
            rows.len() - 1
        });

        let row = &mut rows[at];
        row.3 = row.3.max(args["arg3"].i());

        if stage == 1 {
            row.1 += 1;
            row.2 += i64::from(code == 0);
        }

        if code != 0 {
            match row
                .4
                .iter_mut()
                .find(|item| item.0 == stage && item.1 == code)
            {
                Some(item) => item.2 += 1,
                None => row.4.push((stage, code, 1)),
            }
        }
    }

    rows.retain(|row| row.1 - row.2 >= MIN_CPU_COMMITS);
    // perf-ok: stable order matters (ties keep input order)
    rows.sort_by_key(|row| std::cmp::Reverse((row.1 - row.2) * row.3));

    let mut first_commit: HashMap<i64, &crate::events::Event> = HashMap::new();

    for event in commits {
        first_commit
            .entry(event["args"]["arg0"].i())
            .or_insert(event);
    }

    let pid_of = |surface: i64| {
        first_commit
            .get(&surface)
            .map_or(Value::Null, |event| event["args"]["arg1"].clone())
    };

    Value::from(
        rows.into_iter()
            .map(|(surface, applied, held, bytes, mut reasons)| {
                // perf-ok: stable order matters (ties keep input order)
                reasons.sort_by_key(|item| std::cmp::Reverse(item.2));
                let reasons: Vec<Value> = reasons
                    .into_iter()
                    .map(|(stage, code, count)| {
                        obj! {
                            "stage" => if stage == 0 { "prepare" } else { "apply" },
                            "code" => code,
                            "reason" => reason(code),
                            "commits" => count,
                        }
                    })
                    .collect();

                obj! {
                    "surface" => surface,
                    "pid" => pid_of(surface),
                    "applied" => applied,
                    "held" => held,
                    "buffer_bytes" => bytes,
                    "reasons" => reasons,
                }
            })
            .collect::<Vec<Value>>(),
    )
}

/// One line per surface for a finding: `#13 (pid 7) 285/285 commits of 42 MiB on the
/// CPU: <reason> 280, ...`.
pub fn sentence(routes: &Value) -> Option<String> {
    let lines: Vec<String> = routes
        .items()
        .iter()
        .take(3)
        .map(|row| {
            let reasons: Vec<String> = row["reasons"]
                .items()
                .iter()
                .take(2)
                .map(|item| {
                    format!(
                        "{} at {} ×{}",
                        item["reason"].s(),
                        item["stage"].s(),
                        item["commits"].i()
                    )
                })
                .collect();

            format!(
                "#{} (pid {}) {}/{} commits of {} MiB copied on the CPU: {}",
                row["surface"].i(),
                row["pid"].i(),
                row["applied"].i() - row["held"].i(),
                row["applied"].i(),
                row["buffer_bytes"].i() >> 20,
                reasons.join(", ")
            )
        })
        .collect();

    (!lines.is_empty()).then(|| format!("GPU copy skipped for {}", lines.join("; ")))
}

/// Report section: every CPU-copied surface with its reasons; empty when none.
pub fn markdown(routes: &Value) -> Vec<String> {
    if routes.items().is_empty() {
        return Vec::new();
    }

    let mut lines = vec![
        String::new(),
        "## Shm copy routes".to_owned(),
        "Large shm commits the GPU did not copy from client pages (wm `shm-route`).".to_owned(),
    ];

    for row in routes.items() {
        lines.push(format!(
            "- #{} (pid {}) · {} MiB buffer · {}/{} applied commits on the CPU",
            row["surface"].i(),
            row["pid"].i(),
            row["buffer_bytes"].i() >> 20,
            row["applied"].i() - row["held"].i(),
            row["applied"].i(),
        ));

        for item in row["reasons"].items() {
            lines.push(format!(
                "  - {} ×{} · {}",
                item["stage"].s(),
                item["commits"].i(),
                item["reason"].s()
            ));
        }
    }

    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;
    use std::rc::Rc;

    fn event(text: &str) -> crate::events::Event {
        Rc::new(json::parse(text.as_bytes()).unwrap())
    }

    #[test]
    fn cpu_copied_surfaces_name_their_reasons() {
        let mut routes = Vec::new();

        for _ in 0..12 {
            routes.push(event(
                r#"{"args": {"arg0": 13, "arg1": 0, "arg2": 6, "arg3": 44040192}}"#,
            ));
            routes.push(event(
                r#"{"args": {"arg0": 13, "arg1": 1, "arg2": 11, "arg3": 44040192}}"#,
            ));
            routes.push(event(
                r#"{"args": {"arg0": 5, "arg1": 1, "arg2": 0, "arg3": 4096000}}"#,
            ));
        }

        let commits = vec![event(r#"{"args": {"arg0": 13, "arg1": 302171}}"#)];
        let summary = summarize(&routes, &commits);

        assert_eq!(summary.items().len(), 1, "held surfaces are left out");
        let text = sentence(&summary).unwrap();
        assert!(
            text.contains("#13 (pid 302171) 12/12 commits of 42 MiB"),
            "{text}"
        );
        assert!(text.contains("unwritten pages"), "{text}");
    }
}
