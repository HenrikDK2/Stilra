//! Why large shm commits were copied on the CPU instead of by the GPU from the
//! client's pages: the wm's `shm-route` instants (`state/shm_gpu.rs::route`), per surface.

use crate::json::Value;
use crate::obj;
use std::collections::HashMap;
use stilra_sys_dmabuf::shm_route::Cause;

/// Name of a `shm-route` reason code (`render/gpu/shm_holds/miss.rs::Miss`), the low byte
/// of arg2; the failing import step and errno above it decode with `Cause::decode`.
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
/// reasons of both stages, largest first.
pub fn summarize(routes: &[crate::events::Event], commits: &[crate::events::Event]) -> Value {
    // (surface, applied, held, bytes, [(stage, arg2, count)]); arg2 keeps step and errno.
    type Row = (i64, i64, i64, i64, Vec<(i64, i64, i64)>);
    let mut rows: Vec<Row> = Vec::new();
    let mut index: HashMap<i64, usize> = HashMap::new();

    for event in routes {
        let args = &event["args"];
        let (surface, stage, detail) = (args["arg0"].i(), args["arg1"].i(), args["arg2"].i());
        let code = detail & 0xff;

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
                .find(|item| item.0 == stage && item.1 == detail)
            {
                Some(item) => item.2 += 1,
                None => row.4.push((stage, detail, 1)),
            }
        }
    }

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
                    .map(|(stage, arg2, count)| {
                        let (code, cause) = Cause::decode(arg2 as u64);

                        obj! {
                            "stage" => if stage == 0 { "prepare" } else { "apply" },
                            "code" => code as i64,
                            "reason" => reason(code as i64),
                            "step" => cause.step.name(),
                            "errno" => i64::from(cause.errno),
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

/// ` [step <name>, errno N]` of a reason that names its failing step; empty otherwise.
fn failure(item: &Value) -> String {
    match item["step"].s() {
        "" | "none" => String::new(),
        step => format!(" [step {step}, errno {}]", item["errno"].i()),
    }
}

/// Rows whose applied commits copied on the CPU at least once; held surfaces stay in the data.
fn copied(routes: &Value) -> impl Iterator<Item = &Value> {
    routes
        .items()
        .iter()
        .filter(|row| row["applied"].i() - row["held"].i() > 0)
}

/// Surfaces listed in the report; report.json keeps every one.
const SHOWN: usize = 20;

/// One line per surface for a finding: `#13 (pid 7) 285/285 commits of 42 MiB on the
/// CPU: <reason> 280, ...`.
pub fn sentence(routes: &Value) -> Option<String> {
    let lines: Vec<String> = copied(routes)
        .take(3)
        .map(|row| {
            let reasons: Vec<String> = row["reasons"]
                .items()
                .iter()
                .take(2)
                .map(|item| {
                    format!(
                        "{}{} at {} ×{}",
                        item["reason"].s(),
                        failure(item),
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
    if copied(routes).next().is_none() {
        return Vec::new();
    }

    let mut lines = vec![
        String::new(),
        "## Shm copy routes".to_owned(),
        "Large shm commits the GPU did not copy from client pages (wm `shm-route`).".to_owned(),
    ];

    for row in copied(routes).take(SHOWN) {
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
                "  - {} ×{} · {}{}",
                item["stage"].s(),
                item["commits"].i(),
                item["reason"].s(),
                failure(item)
            ));
        }
    }

    let more = copied(routes).count().saturating_sub(SHOWN);

    if more > 0 {
        lines.push(format!("- {more} more surfaces in report.json"));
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
    fn refusals_name_their_step_and_errno() {
        // arg2 = code 5 | step allocate (9) << 8 | errno ENOMEM (12) << 16.
        let arg2 = 5 | 9 << 8 | 12 << 16;
        let routes: Vec<_> = (0..12)
            .map(|_| {
                event(&format!(
                    r#"{{"args": {{"arg0": 7, "arg1": 1, "arg2": {arg2}, "arg3": 8388608}}}}"#
                ))
            })
            .collect();
        let summary = summarize(&routes, &[]);
        let text = sentence(&summary).unwrap();

        assert!(text.contains("[step allocate, errno 12]"), "{text}");
        assert!(text.contains("import refused"), "{text}");
        assert_eq!(summary.items()[0]["reasons"].items()[0]["code"].i(), 5);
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

        assert_eq!(summary.items().len(), 2, "held surfaces stay in the data");
        assert_eq!(
            copied(&summary).count(),
            1,
            "the report lists CPU copies only"
        );
        let text = sentence(&summary).unwrap();
        assert!(
            text.contains("#13 (pid 302171) 12/12 commits of 42 MiB"),
            "{text}"
        );
        assert!(text.contains("unwritten pages"), "{text}");
    }
}
