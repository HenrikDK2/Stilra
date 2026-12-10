//! Digester for the trigger tools (`send_later`, `delete_trigger`, `list_triggers`).

use super::digest_kinds::title;
use super::digest_shape::{either, find, page_tail, pairs, s, truthy};
use crate::common::json::Json;

fn trigger_rows<'a>(obj: &'a Json, depth: usize, rows: &mut Vec<&'a Json>) {
    if depth > 4 {
        return;
    }

    if obj
        .get("id")
        .as_str()
        .is_some_and(|id| id.starts_with("trig_"))
    {
        rows.push(obj);

        return;
    }

    let children: Vec<&Json> = match obj {
        Json::Obj(fields) => fields.iter().map(|(_, v)| v).collect(),
        Json::Arr(items) => items.iter().collect(),
        _ => Vec::new(),
    };

    for child in children {
        trigger_rows(child, depth + 1, rows);
    }
}

pub fn triggers(payload: &Json) -> Option<Vec<String>> {
    let mut rows = Vec::new();
    trigger_rows(payload, 0, &mut rows);

    if rows.is_empty() {
        let id = find(payload, "trigger_id", 0);

        return truthy(id).then(|| {
            vec![pairs(vec![
                ("id", id.clone()),
                ("next_run_at", find(payload, "next_run_at", 0).clone()),
            ])]
        });
    }

    let mut lines: Vec<String> = rows
        .iter()
        .map(|row| {
            pairs(vec![
                ("id", row.get("id").clone()),
                ("name", title(row.get("name"))),
                (
                    "next_run_at",
                    either(row.get("next_run_at"), row.get("run_once_at")).clone(),
                ),
                (
                    "enabled",
                    if row.get("enabled").as_bool() == Some(false) {
                        s("false")
                    } else {
                        Json::Null
                    },
                ),
            ])
        })
        .collect();

    if truthy(payload.get("has_more")) {
        lines.push(page_tail(payload));
    }

    Some(lines)
}
