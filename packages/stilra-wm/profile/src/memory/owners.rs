//! Trace-owned allocation series.

use super::key;
use super::series::{Series, part};
use crate::json::Value;
use crate::{num, py};
use std::collections::{HashMap, HashSet};

/// Slots in first-seen order with O(1) membership.
#[derive(Default)]
pub(super) struct Slots {
    order: Vec<String>,
    seen: HashSet<String>,
}

impl Slots {
    fn contains(&self, slot: &str) -> bool {
        self.seen.contains(slot)
    }

    fn insert(&mut self, slot: &str) {
        if !self.seen.contains(slot) {
            self.seen.insert(slot.to_owned());
            self.order.push(slot.to_owned());
        }
    }

    fn iter(&self) -> impl Iterator<Item = &String> {
        self.order.iter()
    }
}

pub(super) struct Owners<'a> {
    pub series: Series,
    pub live: HashMap<String, Slots>,
    pub sampled: HashMap<String, Slots>,
    pub apps: HashMap<String, Value>,
    pub idle: &'a Value,
}

fn owner_detail(
    source: &str,
    args: &Value,
    owner_id: &Value,
    apps: &HashMap<String, Value>,
) -> String {
    if source.starts_with("Surface ") {
        let surface = &args["id"];
        let app = apps
            .get(&part(surface))
            .filter(|app| app.truthy())
            .map_or_else(|| "?".to_owned(), py::str_of);
        return format!("{app} #{}", py::str_of(surface));
    }

    if source.starts_with("Vulkan heap ") {
        return format!("heap {}", py::str_of(owner_id));
    }

    if args["width"].truthy() && args["height"].truthy() {
        let size = format!(
            "{}×{}",
            py::str_of(&args["width"]),
            py::str_of(&args["height"])
        );
        return if owner_id.truthy() {
            format!("{size} · #{}", py::str_of(owner_id))
        } else {
            size
        };
    }

    if owner_id.truthy() {
        format!("#{}", py::str_of(owner_id))
    } else {
        String::new()
    }
}

impl Owners<'_> {
    pub fn event(&mut self, event: &Value, identities: &HashMap<String, Vec<(Value, Value)>>) {
        let pid = &event["pid"];
        let empty = Vec::new();
        let generations = identities.get(&part(pid)).unwrap_or(&empty);
        let mut start = event["process_start_ticks"].clone();

        if start.is_null() {
            match generations.as_slice() {
                [(only, _)] => start = only.clone(),
                [] => {}
                _ => return,
            }
        }

        let process_key = key(&[pid, &start]);
        let name = event["name"].s();
        let source = name.strip_prefix("memory:").unwrap_or(name);

        let stamp = if event.has("ts") {
            Value::Int(crate::events::stamp(event))
        } else {
            Value::Null
        };

        if source == "Sample" {
            let sampled = self.sampled.remove(&process_key).unwrap_or_default();

            for slot in self
                .live
                .get(&process_key)
                .into_iter()
                .flat_map(Slots::iter)
                .filter(|slot| !sampled.contains(slot))
            {
                self.series
                    .update_retained(slot, &Value::Int(0), &stamp, self.idle, &[]);
            }

            self.live.insert(process_key, sampled);
            return;
        }

        let args = &event["args"];

        let owner_id = if args.has("id") {
            args["id"].clone()
        } else {
            Value::Int(0)
        };
        let mut detail = owner_detail(source, args, &owner_id, &self.apps);
        let slot = format!(
            "{process_key}\u{1e}{}\u{1e}{}",
            py::repr(&Value::from(source)),
            part(&owner_id)
        );
        let sampled = self.sampled.entry(process_key).or_default();

        sampled.insert(&slot);

        if let Some(previous) = self
            .series
            .get(&slot)
            .filter(|previous| num::cmp(&args["value"], &previous["peak"]).is_lt())
        {
            detail = previous["detail"].s().to_owned();
        }

        let label = generations
            .iter()
            .find(|(started, _)| !start.is_null() && part(started) == part(&start))
            .map_or_else(|| Value::from(py::str_of(pid)), |(_, name)| name.clone());
        let labels = [
            ("pid", pid.clone()),
            ("process_start_ticks", start),
            ("name", label),
            ("source", Value::from(source)),
            ("detail", Value::from(detail.as_str())),
        ];
        self.series
            .update_retained(&slot, &args["value"], &stamp, self.idle, &labels);

        if let Some(row) = self.series.get_mut(&slot) {
            row.set("detail", detail);
            if source.starts_with("Surface ") && args["value"] == row["peak"] {
                row.set("peak_width", args["width"].clone());
                row.set("peak_height", args["height"].clone());
                row.set("peak_sample_ns", stamp);
            }
        }
    }
}

#[cfg(test)]
mod tests;
