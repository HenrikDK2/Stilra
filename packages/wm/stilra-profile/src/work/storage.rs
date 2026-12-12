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
