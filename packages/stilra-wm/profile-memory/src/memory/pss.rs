//! Rolling captures have process rollups but no per-mapping attribution.
use crate::json::Value;
use crate::obj;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

const LIMIT: usize = 16;
type Identity = (i64, i64);

fn counter(value: &Value) -> Option<i64> {
    match value {
        Value::Int(number) if *number >= 0 => Some(*number),
        _ => None,
    }
}

struct Reading<'a> {
    name: &'a str,
    kib: Option<i64>,
    stamp: Option<i64>,
}

struct Snapshot<'a> {
    tick: Option<i64>,
    rows: BTreeMap<Identity, Reading<'a>>,
    invalid: usize,
}

impl<'a> Snapshot<'a> {
    fn new(sample: &'a Value) -> Self {
        let tick = counter(&sample["mono_ns"]);
        let mut rows = BTreeMap::new();
        let mut invalid = 0;
        for row in sample["processes"].items() {
            if !matches!(row["source"].s(), "stilra" | "component") {
                continue;
            }
            let (Some(pid), Some(started)) = (
                counter(&row["pid"]).filter(|p| *p > 0),
                counter(&row["started"]),
            ) else {
                invalid += 1;
                continue;
            };
            let stamp = counter(&row["pss_mono_ns"]).filter(|t| *t > 0 && Some(*t) <= tick);
            let kib = counter(&row["pss_kib"]).filter(|size| {
                // Older rings wrote zero for failed reads and omitted the observation tick.
                stamp.is_some() || (!row.has("pss_mono_ns") && *size > 0)
            });
            let reading = Reading {
                name: row["name"].s(),
                kib,
                stamp: stamp.filter(|_| kib.is_some()),
            };
            if rows.insert((pid, started), reading).is_some() {
                invalid += 1;
            }
        }

        Self {
            tick,
            rows,
            invalid,
        }
    }

    fn summary(&self) -> Value {
        let mut sorted: Vec<_> = self.rows.iter().collect();
        sorted.sort_unstable_by_key(|(id, row)| (std::cmp::Reverse(row.kib), **id));
        let processes: Vec<_> = sorted
            .iter()
            .take(LIMIT)
            .map(|((pid, started), row)| {
                obj! {
                    "pid" => *pid, "started" => *started,
                    "name" => row.name.chars().take(64).collect::<String>(),
                    "pss_kib" => row.kib, "pss_mono_ns" => row.stamp,
                    "age_ns" => self.tick.zip(row.stamp).map(|(now, stamp)| now - stamp),
                }
            })
            .collect();
        let measured = self.rows.values().filter(|row| row.kib.is_some());
        let total = if self.invalid == 0 && !self.rows.is_empty() {
            self.rows
                .values()
                .try_fold(0i64, |sum, row| sum.checked_add(row.kib?))
        } else {
            None
        };

        obj! {
            "mono_ns" => self.tick, "count" => sorted.len(), "invalid" => self.invalid,
            "total_kib" => total, "missing" => sorted.len() - measured.clone().count(),
            "cached" => measured.clone().filter(|r| r.stamp.is_some() && r.stamp != self.tick).count(),
            "unknown_age" => measured.filter(|r| r.stamp.is_none()).count(),
            "omitted" => sorted.len().saturating_sub(LIMIT), "processes" => processes,
        }
    }

    fn matched(&self, last: &Self) -> Value {
        let pairs = self
            .rows
            .iter()
            .filter_map(|(id, row)| Some((row, last.rows.get(id)?)));
        let count = pairs.clone().count();
        let sums = if count > 0 && self.invalid + last.invalid == 0 {
            pairs
                .clone()
                .try_fold((0i64, 0i64), |(a, b), (first, last)| {
                    Some((a.checked_add(first.kib?)?, b.checked_add(last.kib?)?))
                })
        } else {
            None
        };

        // A reused observation cannot establish an independent endpoint.
        let advanced = pairs
            .filter(|(first, last)| first.stamp.zip(last.stamp).is_some_and(|(a, b)| b > a))
            .count();
        obj! {
            "count" => count, "advanced" => advanced,
            "first_kib" => sums.map(|(a, _)| a), "last_kib" => sums.map(|(_, b)| b),
            "delta_kib" => sums.filter(|_| advanced == count).map(|(a, b)| b - a),
        }
    }
}

pub(super) fn summarize(samples: &[Value], idle: &Value) -> Value {
    let (Some(first), Some(last)) = (samples.first(), samples.last()) else {
        return Value::Null;
    };
    let (first, last) = (Snapshot::new(first), Snapshot::new(last));
    if first.rows.is_empty() && last.rows.is_empty() && first.invalid == 0 && last.invalid == 0 {
        return Value::Null;
    }
    obj! {
        "first" => first.summary(), "last" => last.summary(), "matched" => first.matched(&last),
        "idle_periods" => idle.items().len(),
    }
}

fn mib(value: &Value) -> String {
    value.as_f64().map_or_else(
        || "unavailable".into(),
        |kib| format!("{:.2} MiB", kib / 1024.0),
    )
}

pub(super) fn markdown(data: &Value) -> Vec<String> {
    if data.is_null() {
        return Vec::new();
    }
    let mut lines = vec![
        "### Sampled Stilra PSS".into(), "".into(),
        "Only the WM and sampled components are included. Endpoint ticks may reuse earlier readings and may fall outside idle periods.".into(),
    ];
    if data["idle_periods"].i() == 0 {
        lines.push("No idle interval was recorded. Detection requires a frame gap of at least two seconds.".into());
    }
    for (title, snapshot) in [("First", &data["first"]), ("Last", &data["last"])] {
        lines.push(String::new());
        lines.push(format!(
            "{title} tick · {} across {} processes · {} cached · {} unknown age · {} missing · {} invalid · {} omitted below",
            mib(&snapshot["total_kib"]), snapshot["count"].i(), snapshot["cached"].i(),
            snapshot["unknown_age"].i(), snapshot["missing"].i(), snapshot["invalid"].i(), snapshot["omitted"].i()
        ));
        for row in snapshot["processes"].items() {
            let age = match row["age_ns"].as_i64() {
                _ if row["pss_kib"].is_null() => "missing".to_owned(),
                Some(0) => "fresh".to_owned(),
                Some(ns) => format!("cached {:.3} s", ns as f64 / 1e9),
                None => "unknown age".to_owned(),
            };
            let name: String = row["name"]
                .s()
                .chars()
                .filter(|c| c.is_alphanumeric() || "-_.".contains(*c))
                .collect();
            lines.push(format!(
                "- {name} ({}) · {} · {age}",
                row["pid"].i(),
                mib(&row["pss_kib"])
            ));
        }
    }
    let matched = &data["matched"];
    lines.extend([String::new(), format!(
        "Same PID and start time for {} processes · {} to {} · {} with newer readings · change {}",
        matched["count"].i(), mib(&matched["first_kib"]), mib(&matched["last_kib"]),
        matched["advanced"].i(), mib(&matched["delta_kib"])
    ), String::new()]);
    lines
}
