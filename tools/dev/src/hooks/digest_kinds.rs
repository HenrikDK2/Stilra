//! Digesters, one per claude-code-remote tool: payload JSON in, digest lines out (None: pass the
//! raw result through).

use super::digest_shape::{
    FIELD_MAX, RESULT_TEXT_MAX, cents, clip_text, either, field, find, page_tail, pairs, quoted, s,
    short, show, truthy, unwrap,
};

use super::digest_triggers::triggers;

use crate::common::json::Json;

pub type Digester = fn(&Json) -> Option<Vec<String>>;

pub const DIGESTERS: &[(&str, Digester)] = &[
    ("get_session", session),
    ("archive_session", session),
    ("list_sessions", sessions),
    ("list_events", events),
    ("create_session", create),
    ("send_later", triggers),
    ("delete_trigger", triggers),
    ("list_triggers", triggers),
];

pub fn title(value: &Json) -> Json {
    s(quoted(&clip_text(value.as_str().unwrap_or(""), 80)))
}

fn branch_of(context: &Json, meta: &Json) -> Json {
    let mut names: Vec<&str> = meta
        .get("current_branches")
        .fields()
        .iter()
        .filter_map(|(_, v)| v.as_str().filter(|b| !b.is_empty()))
        .collect();
    names.sort_unstable();
    names.dedup();

    if !names.is_empty() {
        return s(names.join(","));
    }

    match find(context, "branches", 0) {
        Json::Arr(items) => s(items.iter().map(show).collect::<Vec<_>>().join(",")),
        other => other.clone(),
    }
}

/// One line for a full session record (get_session, archive_session).
fn session_line(session: &Json) -> String {
    let context = session.get("session_context");
    let meta = session.get("external_metadata");
    let usage = meta.get("context_usage");
    let summary = either(
        session.get("post_turn_summary"),
        meta.get("post_turn_summary"),
    );
    let model = either(context.get("model"), session.get("configured_model"));
    let served = meta.get("last_served_model");
    let conn = session.get("connection_status");
    let used = format!(
        "{}/{}",
        show(usage.get("used_tokens")),
        show(usage.get("max_tokens"))
    );
    let detail = summary.get("status_detail");
    let cost = find(session, "cost_usd", 0);

    pairs(vec![
        ("id", session.get("id").clone()),
        ("title", title(session.get("title"))),
        ("status", short(session.get("session_status"))),
        ("bucket", short(session.get("status_bucket"))),
        (
            "conn",
            if conn.as_str() != Some("connected") {
                conn.clone()
            } else {
                Json::Null
            },
        ),
        ("model", model.clone()),
        (
            "served",
            if truthy(served) && served != model {
                served.clone()
            } else {
                Json::Null
            },
        ),
        (
            "effort",
            either(
                context.get("effort_level"),
                find(session, "effort_level", 0),
            )
            .clone(),
        ),
        ("branch", branch_of(context, meta)),
        ("ctx", if truthy(usage) { s(used) } else { Json::Null }),
        ("status_detail", field(detail, FIELD_MAX)),
        (
            "needs_action",
            field(summary.get("needs_action"), FIELD_MAX),
        ),
        (
            "recent",
            if truthy(detail) {
                Json::Null
            } else {
                field(summary.get("recent_action"), FIELD_MAX)
            },
        ),
        (
            "unpushed_work",
            field(find(session, "unpushed_work", 0), FIELD_MAX),
        ),
        (
            "last_init_error",
            field(find(session, "last_init_error", 0), FIELD_MAX),
        ),
        (
            "cost_usd",
            if matches!(cost, Json::Num(_)) {
                cents(cost)
            } else {
                cost.clone()
            },
        ),
    ])
}

fn session(payload: &Json) -> Option<Vec<String>> {
    let session = unwrap(payload);

    if !session.get("id").as_str()?.starts_with("session_") {
        return None;
    }

    Some(vec![session_line(session)])
}

fn page_rows(payload: &Json) -> Option<&[Json]> {
    match unwrap(payload).get("data") {
        Json::Arr(rows) => Some(rows),
        _ => None,
    }
}

fn sessions(payload: &Json) -> Option<Vec<String>> {
    let mut lines = Vec::new();

    for row in page_rows(payload)? {
        let summary = row.get("post_turn_summary");
        let conn = row.get("connection_status");
        let quiet = matches!(conn, Json::Null) || conn.as_str() == Some("connected");

        if matches!(row.get("id"), Json::Null) {
            return None;
        }

        lines.push(pairs(vec![
            ("id", row.get("id").clone()),
            ("title", title(row.get("title"))),
            ("bucket", short(row.get("status_bucket"))),
            ("updated", row.get("updated_at").clone()),
            ("conn", if quiet { Json::Null } else { conn.clone() }),
            (
                "needs_action",
                field(summary.get("needs_action"), FIELD_MAX),
            ),
        ]));
    }

    lines.push(page_tail(unwrap(payload)));

    Some(lines)
}

/// A list_events page made only of `result` events.
fn events(payload: &Json) -> Option<Vec<String>> {
    let rows = page_rows(payload)?;

    if rows
        .iter()
        .any(|r| !matches!(r.get("result"), Json::Obj(_)))
    {
        return None;
    }

    let mut lines = Vec::new();

    for row in rows {
        let mut merged: Vec<(String, Json)> = row.get("result").fields().to_vec();

        for (key, value) in row
            .get("result")
            .get("internal_anthropic_catchall")
            .fields()
        {
            merged.retain(|(k, _)| k != key);
            merged.push((key.clone(), value.clone()));
        }

        let event = Json::Obj(merged);
        let subtype = event.get("subtype");
        let cost = event.get("total_cost_usd");
        let denials = event.get("permission_denials").items().len();
        let head = pairs(vec![
            ("at", row.get("created_at").clone()),
            (
                "is_error",
                s(if truthy(event.get("is_error")) {
                    "true"
                } else {
                    "false"
                }),
            ),
            ("stop", event.get("stop_reason").clone()),
            (
                "subtype",
                if subtype.as_str() == Some("success") {
                    Json::Null
                } else {
                    subtype.clone()
                },
            ),
            ("turns", event.get("num_turns").clone()),
            (
                "cost_usd",
                if matches!(cost, Json::Num(_)) {
                    cents(cost)
                } else {
                    cost.clone()
                },
            ),
            (
                "denials",
                if denials > 0 {
                    Json::Num(denials as f64)
                } else {
                    Json::Null
                },
            ),
        ]);
        let result = event.get("result");

        let result = if truthy(result) {
            result.clone()
        } else {
            s("")
        };

        lines.push(format!(
            "- {head}\n  result: {}",
            super::digest_shape::clip(&result, RESULT_TEXT_MAX)
        ));
    }

    lines.push(page_tail(unwrap(payload)));

    Some(lines)
}

fn create(payload: &Json) -> Option<Vec<String>> {
    let session = unwrap(payload);

    if !matches!(session, Json::Obj(_)) {
        return None;
    }

    let id = either(session.get("id"), session.get("session_id"));
    let error = session.get("error");

    if !truthy(id) && !truthy(error) {
        return None;
    }

    let status = either(session.get("session_status"), session.get("status"));

    Some(vec![pairs(vec![
        ("id", id.clone()),
        ("status", short(status)),
        ("error", field(error, FIELD_MAX)),
    ])])
}
