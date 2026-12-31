//! Commit evidence carries a surface, row operations carry geometry. Neither has a common job ID.
use super::{Dict, Value, obj};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Transfers {
    surfaces: BTreeMap<(i64, &'static str), Commit>,
    requests: BTreeMap<(&'static str, i64, i64, i64), Request>,
}

#[derive(Default)]
struct Commit {
    count: usize,
    copied: i128,
    declared: i128,
}

#[derive(Default)]
struct Request {
    count: usize,
    wall_ns: i128,
    wall_count: usize,
    cpu_ns: i128,
    cpu_count: usize,
    compared: i128,
    changed: i128,
}

impl Transfers {
    pub(super) fn commit(&mut self, args: &Value) {
        let (Value::Int(id), Value::Int(bytes), Value::Int(pixels), Value::Int(path)) =
            (&args["arg0"], &args["arg1"], &args["arg2"], &args["arg3"])
        else {
            return;
        };

        if *id <= 0 || *bytes < 0 || *pixels < 0 {
            return;
        }

        let route = match path {
            0 => "SHM",
            1 => "DMA-BUF",
            2 => "prepared SHM",
            3 => "held for GPU",
            _ => return,
        };
        let row = self.surfaces.entry((*id, route)).or_default();
        row.count += 1;
        row.copied += i128::from(*bytes);
        row.declared += i128::from(*pixels);
    }

    pub(super) fn rows(
        &mut self,
        event: &Value,
        backend: &'static str,
        width: i64,
        stride: i64,
        height: i64,
    ) {
        if width <= 0 || height <= 0 || stride < width {
            return;
        }

        let row = self
            .requests
            .entry((backend, width, stride, height))
            .or_default();
        row.count += 1;
        if event["dur"].is_number() && event["dur"].f() >= 0. {
            row.wall_count += 1;
            row.wall_ns += i128::from(crate::py::round0(event["dur"].f() * 1000.));
        }
        let cpu = event["args"]["arg3"].i();
        if cpu > 0 {
            row.cpu_count += 1;
            row.cpu_ns += i128::from(cpu - 1);
        }
        let encoded = event["args"]["arg1"].i() & 0xffff_ffff;
        if (1..=height + 1).contains(&encoded) {
            row.compared += i128::from(height);
            row.changed += i128::from(encoded - 1);
        }
    }

    pub(super) fn export(self, data: &mut Dict) {
        let mut commits: Vec<_> = self
            .surfaces
            .into_iter()
            .map(|((id, route), row)| {
                obj! {
                    "surface" => id, "route" => route, "count" => row.count,
                    "declared_pixels" => row.declared,"copied_bytes" => row.copied,
                }
            })
            .collect();
        // perf-ok: stable order matters (ties keep input order)
        commits.sort_by_key(|row| std::cmp::Reverse(row["copied_bytes"].as_i128()));
        data.insert("commit_copies", commits);

        let mut requests: Vec<_> = self
            .requests
            .into_iter()
            .map(|((backend, width, stride, height), row)| {
                let bytes = i128::from(width) * i128::from(height) * row.count as i128;
                obj! {
                "backend" => backend,"width_bytes"=>width,"stride_bytes"=>stride,"rows"=>height,
                "count" => row.count,"requested_bytes" => bytes,
                "wall_count"=>row.wall_count,"wall_ns"=>(row.wall_count>0).then_some(row.wall_ns),
                "cpu_count"=>row.cpu_count,"cpu_ns"=>(row.cpu_count>0).then_some(row.cpu_ns),
                "compared_rows"=>(row.compared>0).then_some(row.compared),
                "changed_rows" => (row.compared>0).then_some(row.changed),
                }
            })
            .collect();
        // perf-ok: stable order matters (ties keep input order)
        requests.sort_by_key(|row| std::cmp::Reverse(row["requested_bytes"].as_i128()));
        data.insert("shm_requests", requests);
    }
}

fn timing(ns: &Value, count: &Value) -> String {
    if ns.is_null() {
        "unknown".into()
    } else {
        format!("{:.3} ms (n={})", ns.f() / 1e6, count.i())
    }
}

fn display<'a>(lines: &mut Vec<String>, rows: &'a [Value]) -> &'a [Value] {
    const LIMIT: usize = 32;
    if rows.is_empty() {
        lines.push("- No retained observations.".into());
    }
    if rows.len() > LIMIT {
        lines.push(format!(
            "- Showing {LIMIT} of {} groups. All groups are in report.json.",
            rows.len()
        ));
    }
    &rows[..LIMIT.min(rows.len())]
}

pub(super) fn markdown(data: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    let requests = data["shm_requests"].items();
    let commits = data["commit_copies"].items();
    if requests.is_empty() && commits.is_empty() {
        return vec!["- SHM requests and commit copies unavailable".into()];
    }
    lines.push("### Commit copies by surface and route".into());
    lines.push("Declared damage can overlap. Bytes count writes to retained storage or staging. GPU traffic and discarded preparations remain unknown.".into());
    for row in display(&mut lines, commits) {
        lines.push(format!(
            "- Surface {} · {} · observations {} · {} px declared · {} B copied",
            row["surface"].i(),
            row["route"].s(),
            row["count"].i(),
            row["declared_pixels"].i(),
            row["copied_bytes"].i()
        ));
    }
    lines.push("### SHM requests by geometry".into());
    lines.push("Request sizes exclude padding. Row events lack surface and job IDs. Groups combine both recency flags. CPU and elapsed totals cover only the indicated observations.".into());
    for row in display(&mut lines, requests) {
        let changes = if row["compared_rows"].is_null() {
            "unknown".into()
        } else {
            format!("{}/{}", row["changed_rows"].i(), row["compared_rows"].i())
        };
        lines.push(format!("- {} · {} B × {} rows · stride {} B · requests {} · {} B requested · changed rows {changes} · CPU {} · elapsed {}",
            row["backend"].s(),row["width_bytes"].i(),row["rows"].i(),row["stride_bytes"].i(),row["count"].i(),row["requested_bytes"].i(),
            timing(&row["cpu_ns"],&row["cpu_count"]),timing(&row["wall_ns"],&row["wall_count"])));
    }
    lines
}

#[test]
fn dimensions_do_not_conflate_worker_and_compare_sizes_or_infer_discard() {
    let mut costs = super::Costs::default();
    for (height, flags, changed, cpu) in [(1278, 3, 0, 0), (1080, 6, 1, 101), (1080, 6 | 256, 6, 0)]
    {
        costs.observe(
            true,
            "shm-rows",
            &obj! {"dur" => 10,"args" => obj! {
                "arg0" => (6624_i64<<32)+6656,"arg1" => ((height as i64)<<32)+changed,
                "arg2" => flags,"arg3" => cpu,
            }},
        );
    }
    for (surface, route, bytes) in [(2, 2, 8465472), (2, 0, 0), (1, 3, 0)] {
        costs.observe(
            true,
            "commit-copy",
            &obj! {"args" => obj! {
                "arg0"=>surface,"arg1"=>bytes,"arg2"=>100,"arg3"=>route
            }},
        );
    }
    let report = costs.summary();
    let rows = report["shm_requests"].items();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["requested_bytes"].i(), 6624 * 1080 * 2);
    assert_eq!(rows[0]["compared_rows"].i(), 2160);
    assert_eq!(rows[0]["changed_rows"].i(), 5);
    assert_eq!(rows[0]["cpu_count"].i(), 1);
    assert_eq!(rows[0]["cpu_ns"].i(), 100);
    assert!(rows[1]["cpu_ns"].is_null());
    assert!(rows[1]["changed_rows"].is_null());
    assert_eq!(report["commit_copies"].items().len(), 3);
    assert_eq!(report["commit_copies"][0]["route"].s(), "prepared SHM");
    assert_eq!(report["commit_copies"][0]["declared_pixels"].i(), 100);
    assert!(
        markdown(&report)
            .join(" ")
            .contains("discarded preparations remain unknown")
    );
}
