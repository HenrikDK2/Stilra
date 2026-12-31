//! Aggregate retained observations as the merge streams them, without another event list.
mod gpu_sim;
mod pixels;
mod services;
mod shm;
mod storage;
use crate::json::{Dict, Value};
use crate::{events, obj};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Costs {
    groups: BTreeMap<&'static str, BTreeMap<(String, &'static str), Totals>>,
    transfers: shm::Transfers,
    socket_ns: Option<i64>,
}

#[derive(Default)]
struct Totals {
    count: i64,
    total: i64,
    peak: Option<i64>,
    peak_ns: Option<i64>,
    paired: Option<(i64, i64)>,
}

impl Costs {
    fn add(
        &mut self,
        event: &Value,
        group: &'static str,
        path: impl Into<String>,
        unit: &'static str,
        amount: i64,
    ) {
        let totals = self
            .groups
            .entry(group)
            .or_default()
            .entry((path.into(), unit))
            .or_default();
        totals.count += 1;
        totals.total = totals.total.saturating_add(amount);
        if totals.peak.is_none_or(|peak| amount > peak) {
            if group == "surface backing" {
                totals.paired = Some((event["args"]["arg1"].i(), event["args"]["arg2"].i()));
            }
            totals.peak = Some(amount);
            totals.peak_ns = event["ts"].truthy().then(|| events::stamp(event));
        }
    }

    pub fn observe(&mut self, compositor: bool, name: &str, event: &Value) {
        if !compositor {
            self.service(name, event);
            return;
        }

        let args = &event["args"];
        let arg = |key: &str| args[key].i();
        match name {
            "wm-startup" if event["ts"].truthy() => self.startup(event, arg("arg0")),
            "shm-rows" => self.rows(event),
            "commit-copy" => self.transfers.commit(args),
            "scale-path" => self.scaling(event),
            "surface-scene" if arg("arg3") > 0 => {
                self.add(
                    event,
                    "scene",
                    scene(arg("arg2") & 0xff, arg("arg3")),
                    "px",
                    arg("arg1"),
                );
            }
            "gpu-sim" | "gpu-sim-data" | "gpu-sim-cost" => self.gpu_sim(event, name),
            "scene-cover" => {
                self.add(event, "visibility", "damaged", "px", arg("arg0"));
                self.add(
                    event,
                    "visibility",
                    "covered by occluders",
                    "px",
                    arg("arg1"),
                );
                self.add(event, "visibility", "background fill", "px", arg("arg2"));
            }
            "hdr-pass" => {
                let pass = match arg("arg0") {
                    1 => "COLOR frame",
                    2 => "COLOR native",
                    3 => "ENCODE",
                    4 => "ENCODE ICC",
                    _ => return,
                };
                self.add(
                    event,
                    "HDR",
                    format!("{pass} TF {} → {}", arg("arg2") & 0xff, arg("arg3")),
                    "px",
                    arg("arg1"),
                );
            }
            _ => self.storage(name, event),
        }
    }

    pub fn summary(self) -> Value {
        let mut data = Dict::new();
        self.transfers.export(&mut data);
        for (group, paths) in self.groups {
            let gauge = matches!(group, "storage" | "surface backing");
            let mut rows: Vec<_> = paths.into_iter().map(|((path,unit),totals)| {
                let mut row = obj! {
                    "path" => path, "unit" => unit, "count" => totals.count,
                    "total" => (!gauge).then_some(totals.total), "peak" => totals.peak, "peak_at_ns" => totals.peak_ns,
                };
                if let Some((main,parked)) = totals.paired {
                    row.set("main_bytes",main);
                    row.set("parked_bytes",parked);
                }
                row
            }).collect();
            // perf-ok: stable order matters (ties keep input order)
            rows.sort_by_key(|row| {
                std::cmp::Reverse(if gauge {
                    row["peak"].i()
                } else {
                    row["total"].i()
                })
            });
            data.insert(group, rows);
        }
        Value::Dict(data)
    }
}

fn scene(flags: i64, shader: i64) -> String {
    if shader == 1 {
        return "visit without image draw".into();
    }
    let mut path = match shader {
        2 => "BLIT",
        3 => "FILL",
        _ => "unknown",
    }
    .to_owned();
    path.push_str(match flags & 3 {
        3 => " declared opaque",
        1 => " unknown alpha",
        0 => " opaque format",
        _ => " opaque solid",
    });
    for (bit, label) in [
        (4, " translucent"),
        (8, " rounded"),
        (16, " animated"),
        (32, " excluded"),
        (64, " scaled"),
        (128, " cropped"),
        (256, " background"),
        (512, " backdrop"),
        (1024, " filtered"),
    ] {
        if flags & bit != 0 {
            path.push_str(label);
        }
    }
    path
}

pub fn markdown(data: &Value) -> Vec<String> {
    let mut lines = vec![
        String::new(),
        "## Work by path".into(),
        "Retained observations only. Missing paths are unobserved. Areas count repeated draws. gpu sim rows are simulated (lavapipe), unconfirmed on owner hardware. Wall time includes waits. See work_costs in report.json for all paths and peak timestamps.".into(),
    ];
    for group in [
        "startup",
        "visibility",
        "scene",
        "gpu sim",
        "HDR",
        "scaling",
        "texture",
        "texture stages",
        "readback",
        "capture",
        "capture plan",
        "close",
        "storage",
        "surface backing",
        "panel",
        "notifications",
        "wallpaper",
    ] {
        let rows = data[group].items();
        if rows.is_empty() {
            lines.push(format!("- {group} — unavailable"));
        }
        for row in rows.iter().take(6) {
            if group == "surface backing" {
                lines.push(format!(
                    "- {} · same-event logical peak {} B ({} main + {} parked), residency unknown",
                    row["path"].s(),
                    row["peak"].i(),
                    row["main_bytes"].i(),
                    row["parked_bytes"].i()
                ));
                continue;
            }
            if group == "storage" {
                lines.push(format!(
                    "- storage · {} — {} observations, {} B peak",
                    row["path"].s(),
                    row["count"].i(),
                    row["peak"].i()
                ));
                continue;
            }
            lines.push(format!(
                "- {group} · {} — {} observations, {} {} total, {} {} peak",
                row["path"].s(),
                row["count"].i(),
                row["total"].i(),
                row["unit"].s(),
                row["peak"].i(),
                row["unit"].s()
            ));
        }
    }
    lines.extend(shm::markdown(data));
    lines
}

#[test]
fn separates_row_pitch_and_keeps_unknown_change_counts_absent() {
    let mut costs = Costs::default();
    for (pitch, changed) in [(12, 0), (16, 1)] {
        costs.observe(true, "shm-rows", &obj! {"dur" => 1.5, "args" => obj! {
            "arg0" => (12_i64 << 32) + pitch, "arg1" => (8_i64 << 32) + changed, "arg2" => 1, "arg3" => 0
        }});
    }
    let report = costs.summary();
    assert_eq!(report["SHM"].items().len(), 2);
    assert_eq!(report["changed"].items().len(), 1);
    assert_eq!(report["changed"].items()[0]["total"].i(), 0);
    assert!(report["SHM CPU"].is_null());
}

#[test]
fn separates_legacy_readback_from_completed_output_bytes() {
    let mut costs = Costs::default();
    costs.observe(true, "capture-readback", &obj! {"dur" => 1.0});
    costs.observe(
        true,
        "capture-readback",
        &obj! {"dur" => 1.0, "args" => obj! {
            "arg0" => 16384, "arg1" => 0, "arg2" => 1, "arg3" => 1
        }},
    );
    costs.observe(
        true,
        "texture-request",
        &obj! {"dur" => 4.0, "args" => obj! {
            "arg0" => 42, "arg1" => 3, "arg2" => 2, "arg3" => 3
        }},
    );
    let report = costs.summary();
    assert_eq!(report["capture"].items()[0]["total"].i(), 16384);
    assert_eq!(report["capture"].items()[0]["count"].i(), 1);
    assert!(report["texture"].items()[0]["path"].s().contains("preview"));
}

#[test]
fn ignored_panel_traffic_is_not_a_wakeup_saving() {
    let mut costs = Costs::default();
    for category in [0, 0, 1] {
        costs.observe(
            false,
            "notification-event",
            &obj! {"args" => obj! {"arg0" => category}},
        );
    }
    let report = costs.summary();
    assert_eq!(report["notifications"].items().len(), 2);
    assert_eq!(report["notifications"].items()[0]["total"].i(), 2);
    assert!(report["panel"].is_null());
}

#[test]
fn startup_requires_socket_observation_and_monotonic_order() {
    let mut costs = Costs::default();
    for (phase, time) in [(3, 1), (1, 4), (2, 3), (3, 9)] {
        costs.observe(
            true,
            "wm-startup",
            &obj! {"ts" => time, "args" => obj! {"arg0" => phase}},
        );
    }
    let report = costs.summary();
    let rows = report["startup"].items();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["path"].s(), "socket to renderer");
    assert_eq!(rows[0]["total"].i(), 5_000);
}
