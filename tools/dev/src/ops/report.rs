//! `last-report`: a worker's final report from a saved list_events JSON file (port of
//! last-report.py).

use super::args::Args;
use crate::common::{Result, finish, json::Json};
use std::process::ExitCode;

/// Every object in a JSON value, parents before children, in document order.
fn walk<'a>(node: &'a Json, out: &mut Vec<&'a Json>) {
    match node {
        Json::Obj(fields) => {
            out.push(node);

            for (_, value) in fields {
                walk(value, out);
            }
        }
        Json::Arr(items) => items.iter().for_each(|item| walk(item, out)),
        _ => {}
    }
}

fn truthy(value: &Json) -> Option<&str> {
    value.as_str().filter(|text| !text.is_empty())
}

fn assistant_texts(nodes: &[&Json]) -> Vec<String> {
    let mut texts = Vec::new();

    for node in nodes {
        let role = truthy(node.get("role")).or_else(|| truthy(node.get("type")));
        let content = node.get("content");

        if role != Some("assistant") {
            continue;
        }

        let blocks: Vec<&str> = match content {
            Json::Str(text) => vec![text.as_str()],
            Json::Arr(items) => items
                .iter()
                .filter(|b| matches!(b, Json::Obj(_)) && b.get("type").as_str() == Some("text"))
                .filter_map(|b| truthy(b.get("text")))
                .collect(),
            _ => continue,
        };

        if !blocks.is_empty() {
            texts.push(blocks.join("\n"));
        }
    }

    texts
}

fn report(args: &[String]) -> Result<()> {
    let parsed = Args::parse(args, &["-n"], &[])?;
    let file = parsed
        .positional
        .first()
        .ok_or("usage: last-report EVENTS.json [-n N]")?;
    let count = parsed.number("-n", 1)?;
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let document = Json::parse(&text)?;
    let mut nodes = Vec::new();
    walk(&document, &mut nodes);
    let results: Vec<&str> = nodes
        .iter()
        .filter(|n| n.get("type").as_str() == Some("result"))
        .filter_map(|n| n.get("result").as_str())
        .collect();

    if let Some(last) = results.last() {
        println!("{last}");

        return Ok(());
    }

    let texts = assistant_texts(&nodes);

    if texts.is_empty() {
        return Err(
            "No assistant text found. Fetch with kinds [assistant, result] and limit 100.".into(),
        );
    }

    let from = texts.len().saturating_sub(count);
    println!("{}", texts[from..].join("\n\n---\n\n"));

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    finish(report(args))
}
