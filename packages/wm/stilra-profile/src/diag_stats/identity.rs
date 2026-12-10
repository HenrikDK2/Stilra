//! `build_identities` of diag_stats.py: surface id to app, pid, process and label.

use super::{Context, Ordered, arg, argi, ordered::union_order};
use crate::json::{Dict, Value};
use crate::py::str_of;
use std::collections::HashMap;

fn pid_key(value: &Value) -> Option<i128> {
    value.as_i128()
}

pub fn build(context: &Context) -> Ordered<i128, Value> {
    let mut names: HashMap<i128, Value> = HashMap::new();
    let mut exes: HashMap<i128, Value> = HashMap::new();

    for sample in context.samples {
        for process in sample["processes"].items() {
            let Some(pid) = pid_key(&process["pid"]) else {
                continue;
            };

            names.insert(pid, process["name"].clone());

            if process["exe"].truthy() {
                exes.insert(pid, process["exe"].clone());
            }
        }
    }

    let mut pids: Ordered<i128, Value> = Ordered::default();
    let mut apps: Ordered<i128, Value> = Ordered::default();

    for span in context
        .spans
        .iter()
        .filter(|span| span["name"].s() == "client-commit")
    {
        if arg(span, 1).truthy() {
            pids.insert(argi(span, 0), arg(span, 1).clone());
        }
    }

    for event in context.instants("surface-owner") {
        if arg(event, 1).truthy() {
            pids.insert(argi(event, 0), arg(event, 1).clone());
        }
    }

    for frame in context.frames {
        for row in frame["surfaces"].items() {
            let surface = row["surface_id"].as_i128().unwrap_or(0);

            if row["app_id"].truthy() {
                apps.insert(surface, row["app_id"].clone());
            }

            let owner = if row["owner_pid"].truthy() {
                &row["owner_pid"]
            } else {
                &row["xwayland"]["producer_pid"]
            };

            if owner.truthy() {
                pids.entry(surface, || owner.clone());
            }
        }
    }

    let first: Vec<i128> = pids.keys().copied().collect();
    let second: Vec<i128> = apps.keys().copied().collect();
    let mut rows = Ordered::default();

    for surface in union_order(&first, &second) {
        let pid = pids.get(&surface).cloned().unwrap_or_default();
        let key = pid_key(&pid);
        let lookup = |table: &HashMap<i128, Value>| {
            key.and_then(|key| table.get(&key))
                .cloned()
                .unwrap_or_default()
        };

        let app_id = apps.get(&surface).cloned().unwrap_or_default();
        let process = lookup(&names);
        let app = if app_id.truthy() { &app_id } else { &process };

        let app_text = if app.truthy() {
            str_of(app)
        } else {
            "?".to_owned()
        };

        let suffix = if pid.truthy() {
            format!(" (pid {})", str_of(&pid))
        } else {
            String::new()
        };
        let mut dict = Dict::new();
        dict.insert("surface", surface);
        dict.insert("app_id", app_id.clone());
        dict.insert("pid", pid);
        dict.insert("process", process.clone());
        dict.insert("exe", lookup(&exes));
        dict.insert("label", format!("{app_text} #{surface}{suffix}"));
        rows.insert(surface, Value::Dict(dict));
    }

    rows
}
