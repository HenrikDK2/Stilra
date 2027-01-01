use super::{Costs, Value};

impl Costs {
    pub(super) fn storage(&mut self, name: &str, event: &Value) {
        let a = &event["args"];
        let id = a["arg0"].i();
        let data = a["arg1"].i();
        let status = a["arg2"].i();
        let flags = a["arg3"].i();
        match name {
            "texture-request" => {
                let cause = [
                    "unknown",
                    "close",
                    "window capture",
                    "preview active",
                    "corners",
                    "scale",
                    "HDR",
                    "SHM fallback",
                    "replacement",
                    "renderer reset",
                ]
                .get(flags as usize)
                .unwrap_or(&"unknown");
                self.wall(event, "texture", &format!("{cause} surface {id}"));
            }
            "texture-stage" => {
                let route = match data {
                    1 => "direct",
                    2 => "staged",
                    _ => "unknown",
                };
                let stage = match status {
                    1 => "prior completion",
                    2 => "page allocation",
                    3 => "pin and import",
                    4 => "staging allocation",
                    5 => "command recording",
                    6 => "queue call",
                    7 => "sync export",
                    8 => "export to fence return",
                    9 => "host copy",
                    10 => "pending overlay",
                    _ => return,
                };
                let result = match flags {
                    1 => "completed",
                    2 => "failed",
                    _ => "unknown",
                };
                self.wall(
                    event,
                    "texture stages",
                    &format!("{route} {stage} ({result})"),
                );
            }
            "texture-readback" => {
                let result = match status {
                    1 => "completed",
                    2 => "failed",
                    _ => "unknown result",
                };
                self.add(
                    event,
                    "readback",
                    format!("surface {id} {result} requested"),
                    "B",
                    data,
                );
            }
            "capture-readback" if flags == 1 => {
                self.add(event, "capture", "scene", "B", id);
                if data > 0 {
                    self.add(event, "capture", "PQ", "B", data);
                }
            }
            "capture-plan" => {
                let reason = match id {
                    1 => "initialize",
                    2 => "PQ bounds",
                    3 => "single",
                    4 => "packing no smaller",
                    5 => "sparse",
                    _ => return,
                };
                self.add(event, "capture plan", reason, "requested px", status);
            }
            "mirror-plan" => self.add(event, "capture plan", "scanout mirror", "B", id),
            "close-decision" => {
                let outcome = match flags {
                    1 => "hidden",
                    2 => "ineligible",
                    3 => "eligible",
                    4 => "no animation",
                    _ => return,
                };
                let source = if status == 1 { "texture" } else { "other" };
                self.wall(event, "close", &format!("{source} {outcome}"));
            }
            _ => self.owners(name, event),
        }
    }

    fn owners(&mut self, name: &str, event: &Value) {
        let a = &event["args"];
        let id = a["arg0"].i();
        let data = a["arg1"].i();
        let status = a["arg2"].i();
        let flags = a["arg3"].i();
        match name {
            "surface-storage" => {
                let change = [
                    "unknown",
                    "commit",
                    "hide",
                    "show",
                    "detach",
                    "role loss",
                    "destroy",
                    "scale",
                    "sample",
                    "restore",
                ]
                .get((flags & 255) as usize)
                .unwrap_or(&"unknown");
                let owner = if flags & 2048 != 0 {
                    "DMA fallback"
                } else {
                    "image"
                };
                let generation = flags >> 16;
                if let (Value::Int(id), Value::Int(main), Value::Int(parked), Value::Int(flags)) =
                    (&a["arg0"], &a["arg1"], &a["arg2"], &a["arg3"])
                    && *id > 0
                    && *main >= 0
                    && *parked >= 0
                    && *flags >= 0
                    && let Some(bytes) = main.checked_add(*parked)
                {
                    self.add(
                        event,
                        "surface backing",
                        format!("surface {id}/{generation} {owner}"),
                        "B",
                        bytes,
                    );
                }

                self.add(
                    event,
                    "storage",
                    format!("surface {id}/{generation} {change} {owner}"),
                    "B",
                    data,
                );
                if status > 0 {
                    self.add(
                        event,
                        "storage",
                        format!("surface {id}/{generation} {change} parked"),
                        "B",
                        status,
                    );
                }
            }
            "reader-storage" => {
                self.add(event, "storage", format!("surface {id} reader"), "B", data)
            }
            "snapshot-storage" => {
                let action = if status == 0 { "released" } else { "taken" };
                self.add(
                    event,
                    "storage",
                    format!("surface {id} snapshot {action}"),
                    "B",
                    data,
                );
            }
            _ => {}
        }
    }
}

#[test]
fn separate_direct_and_staged_intervals_without_inventing_missing_copies() {
    use crate::obj;
    let mut costs = Costs::default();
    for (route, stage, outcome, duration) in [(1, 8, 1, 0.125), (2, 9, 1, 1.75), (2, 8, 2, 3.5)] {
        costs.observe(
            true,
            "texture-stage",
            &obj! {"dur" => duration, "args" => obj! {
                "arg0" => 4, "arg1" => route, "arg2" => stage, "arg3" => outcome
            }},
        );
    }
    let report = costs.summary();
    let rows = report["texture stages"].items();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0]["path"].s(),
        "staged export to fence return (failed)"
    );
    assert_eq!(rows[1]["path"].s(), "staged host copy (completed)");
    assert_eq!(rows[2]["total"].i(), 125);
    assert_eq!(
        rows[2]["path"].s(),
        "direct export to fence return (completed)"
    );
}

#[test]
fn paired_storage_peak_uses_one_observation_with_a_known_parked_size() {
    let mut costs = Costs::default();
    for (ts, main, parked) in [(1, 100, Some(0)), (2, 70, Some(40)), (3, 180, None)] {
        costs.observe(true,"surface-storage",&crate::obj! {
            "ts" => ts, "args" => crate::obj! {"arg0"=>2,"arg1"=>main,"arg2"=>parked,"arg3"=>65537},
        });
    }
    let report = costs.summary();
    let row = &report["surface backing"][0];
    assert_eq!(row["count"].i(), 2);
    assert!(row["total"].is_null());
    assert_eq!(row["peak"].i(), 110);
    assert_eq!(row["main_bytes"].i(), 70);
    assert_eq!(row["parked_bytes"].i(), 40);
    assert_eq!(row["peak_at_ns"].i(), 2000);
}
