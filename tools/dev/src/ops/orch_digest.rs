//! Digest selection: report each fact once, defer quiet items, bound the digest size.

use super::orch::Item;
use super::pyjson;
use crate::common::json::Json;

const DEFER_MAX: i64 = 2 * 3600;
pub const DIGEST_BYTES: usize = 1000;

fn item_json(found: &Item, since: Option<i64>) -> Json {
    let mut out = Json::Obj(Vec::new());

    for (key, value) in [
        ("key", &found.key),
        ("task", &found.task),
        ("text", &found.text),
    ] {
        pyjson::set(&mut out, key, pyjson::text(value));
    }

    pyjson::set(&mut out, "wake", Json::Bool(found.wake));

    if let Some(since) = since {
        pyjson::set(&mut out, "since", pyjson::int(since));
    }

    out
}

/// Filter already-reported items; returns (digest items or empty, memory). Pure.
pub fn select(items: &[Item], memory: &Json, now: i64) -> (Vec<Item>, Json) {
    let mut emitted: Vec<(String, i64)> = memory
        .get("emitted")
        .fields()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_f64().unwrap_or(0.0) as i64))
        .collect();
    let was_emitted = |emitted: &[(String, i64)], key: &str| emitted.iter().any(|(k, _)| k == key);
    let mut deferred: Vec<(Item, i64)> = memory
        .get("deferred")
        .items()
        .iter()
        .filter(|d| !was_emitted(&emitted, d.get("key").as_str().unwrap_or("")))
        .map(|d| {
            let field = |k: &str| d.get(k).as_str().unwrap_or("").to_string();
            (
                Item {
                    key: field("key"),
                    task: field("task"),
                    text: field("text"),
                    wake: d.get("wake").as_bool().unwrap_or(false),
                },
                d.get("since").as_f64().unwrap_or(0.0) as i64,
            )
        })
        .collect();
    let fresh: Vec<&Item> = items
        .iter()
        .filter(|i| !was_emitted(&emitted, &i.key) && !deferred.iter().any(|(d, _)| d.key == i.key))
        .collect();
    deferred.extend(
        fresh
            .iter()
            .filter(|i| !i.wake)
            .map(|i| ((*i).clone(), now)),
    );
    let wake: Vec<Item> = fresh
        .iter()
        .filter(|i| i.wake)
        .map(|i| (*i).clone())
        .collect();
    let overdue = deferred.iter().any(|(_, since)| now - since > DEFER_MAX);
    let emitted_json = |emitted: &[(String, i64)]| {
        Json::Obj(
            emitted
                .iter()
                .map(|(k, v)| (k.clone(), pyjson::int(*v)))
                .collect(),
        )
    };

    if wake.is_empty() && !overdue {
        let rows = deferred
            .iter()
            .map(|(d, since)| item_json(d, Some(*since)))
            .collect();

        return (vec![], memory_json(emitted_json(&emitted), Json::Arr(rows)));
    }

    let out: Vec<Item> = wake
        .into_iter()
        .chain(deferred.into_iter().map(|(d, _)| d))
        .collect();

    for found in &out {
        match emitted.iter_mut().find(|(k, _)| *k == found.key) {
            Some(slot) => slot.1 = now,
            None => emitted.push((found.key.clone(), now)),
        }
    }

    (out, memory_json(emitted_json(&emitted), Json::Arr(vec![])))
}

fn memory_json(emitted: Json, deferred: Json) -> Json {
    Json::Obj(vec![
        ("emitted".to_string(), emitted),
        ("deferred".to_string(), deferred),
    ])
}

/// (text <= limit bytes, overflow lines) for the lead; overflow goes to a file.
pub fn digest(items: &[Item], stamp: &str) -> (String, Vec<String>) {
    let mut lines = vec![format!(
        "orchestrate {stamp}: {} item(s); `scripts/dev/state view` for state",
        items.len()
    )];
    let mut rest: Vec<String> = Vec::new();

    for found in items {
        let line = format!("- {}", found.text);
        let size: usize = lines.iter().map(|l| l.len() + 1).sum::<usize>() + line.len() + 60;

        if size <= DIGEST_BYTES && rest.is_empty() {
            lines.push(line);
        } else {
            rest.push(line);
        }
    }

    if !rest.is_empty() {
        lines.push(format!(
            "+{} more: .target/lead/state/digest-full.txt",
            rest.len()
        ));
    }

    (lines.join("\n"), rest)
}
