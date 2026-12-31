//! Insertion-ordered first/last/peak/growth series.

use crate::json::{Dict, Value};
use crate::{num, py};
use std::collections::HashMap;
use std::fmt::Write;

/// Hashable rendering of one key member (`1` equals `1.0`).
pub fn part(value: &Value) -> String {
    let mut out = String::new();
    write_part(&mut out, value);

    out
}

/// [`part`] appended to `out`, for keys built in a reused buffer.
pub fn write_part(out: &mut String, value: &Value) {
    match value.as_i128() {
        Some(number) if value.is_number() => {
            // Writing to a `String` cannot fail.
            out.write_fmt(format_args!("{number}")).unwrap_or_default();
        }
        _ => out.push_str(&py::repr(value)),
    }
}

/// Rows by a key of several values, rendered as a string.
#[derive(Default)]
pub struct Series {
    index: HashMap<String, usize>,
    pub rows: Vec<Value>,
}

impl Series {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.index.get(key).map(|position| &self.rows[*position])
    }

    /// Where the row of `key` sits in `rows`.
    pub fn position(&self, key: &str) -> Option<usize> {
        self.index.get(key).copied()
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        self.index
            .get(key)
            .map(|position| &mut self.rows[*position])
    }

    /// Record `value` in the row of `key`; returns the row.
    pub fn update(&mut self, key: &str, value: &Value, labels: &[(&str, Value)]) -> &mut Value {
        let next = self.rows.len();
        // A known row costs no copy of its key.
        let position = self.position(key).unwrap_or_else(|| {
            self.index.insert(key.to_owned(), next);
            next
        });

        if position == next {
            let mut row: Dict = labels
                .iter()
                .map(|(name, label)| ((*name).to_owned(), label.clone()))
                .collect();
            row.insert("first", value.clone());
            row.insert("last", value.clone());
            row.insert("peak", value.clone());
            self.rows.push(Value::Dict(row));
        }

        let row = &mut self.rows[position];
        row.set("last", value.clone());

        if num::cmp(value, &row["peak"]).is_gt() {
            row.set("peak", value.clone());
        }

        let growth = num::sub(value, &row["first"]);
        row.set("growth", growth);

        row
    }

    /// [`update`](Self::update), also noting what stays allocated through idle periods.
    pub fn update_retained(
        &mut self,
        key: &str,
        value: &Value,
        stamp: &Value,
        idle: &Value,
        labels: &[(&str, Value)],
    ) {
        let previous = self.get(key);
        let elapsed = previous.map_or(Value::Int(0), |row| num::sub(value, &row["last"]));
        let before = previous.map_or(Value::Null, |row| row["last_sample_ns"].clone());
        let row = self.update(key, value, labels);

        if !row.has("first_sample_ns") {
            row.set("first_sample_ns", stamp.clone());
        }

        row.set("last_sample_ns", stamp.clone());

        let previous = if row.has("samples") {
            row["samples"].clone()
        } else {
            Value::Int(0)
        };
        let samples = num::add(&previous, &Value::Int(1));
        row.set("samples", samples);

        if before.is_null() || stamp.is_null() || num::ge(&before, stamp) {
            return;
        }

        let inside = idle
            .items()
            .iter()
            .any(|span| num::ge(&before, &span["start_ns"]) && num::ge(&span["end_ns"], stamp));
        let phase = if inside { "idle" } else { "other" };
        let Some(dict) = row.as_dict_mut() else {
            return;
        };

        let phases = dict.entry("growth_by_phase", || Value::Dict(Dict::new()));
        let Some(phases) = phases.as_dict_mut() else {
            return;
        };

        let growth = phases.entry(phase, || {
            crate::obj! { "net_bytes" => 0, "increases" => 0, "decreases" => 0, "intervals" => 0 }
        });
        let sign = num::cmp(&elapsed, &Value::Int(0));
        let updates = [
            ("net_bytes", elapsed),
            ("increases", Value::Int(i64::from(sign.is_gt()))),
            ("decreases", Value::Int(i64::from(sign.is_lt()))),
            ("intervals", Value::Int(1)),
        ];

        for (name, amount) in updates {
            let total = num::add(&growth[name], &amount);
            growth.set(name, total);
        }
    }

    /// By descending peak, then source.
    pub fn ranking(&self) -> Vec<Value> {
        let mut rows = self.rows.clone();
        // perf-ok: stable order matters (ties keep input order)
        rows.sort_by(|left, right| {
            num::cmp(&right["peak"], &left["peak"])
                .then_with(|| left["source"].s().cmp(right["source"].s()))
        });

        rows
    }
}

#[cfg(test)]
mod tests {
    use crate::json::Value;
    use crate::{list, obj};

    #[test]
    fn owners_name_surfaces_and_count_samples_as_integers() {
        let sample =
            obj! { "processes" => list![obj! { "pid" => 7, "started" => 3, "name" => "wm" }] };
        let event = |ts: i64, value: i64| {
            obj! {
                "pid" => 7,
                "ts" => ts,
                "name" => "memory:Surface texture",
                "args" => obj! { "id" => 2, "value" => value },
            }
        };

        let events = [
            event(1, 10).into(),
            event(2, 30).into(),
            event(3, 20).into(),
        ];
        let surfaces = list![obj! { "surface_id" => 2, "app_id" => "panel" }];
        let idle = list![obj! { "start_ns" => 0, "end_ns" => 2500 }];
        let memory = super::super::summarize(&[sample], &events, &surfaces, &idle);
        let owner = &memory["owners"][0];
        assert_eq!(owner["detail"], Value::from("panel #2"));
        assert_eq!(owner["name"], Value::from("wm"));
        assert_eq!(owner["samples"], Value::Int(3));
        assert_eq!(owner["peak"], Value::Int(30));
        assert_eq!(owner["growth"], Value::Int(10));
        assert_eq!(
            owner["growth_by_phase"]["idle"]["net_bytes"],
            Value::Int(20)
        );
        assert_eq!(
            owner["growth_by_phase"]["other"]["decreases"],
            Value::Int(1)
        );
    }
}
