//! Merge sampled heap sites by primary frame.

use super::symbols::{Located, chain, locate, primary};
use crate::addr2line::{Answers, Requests};
use crate::json::{Dict, Value};
use crate::{num, obj};
use std::collections::{BTreeSet, HashMap};

const FRAMES_SHOWN: usize = 4;

fn merge_site(
    merged: &mut Vec<Value>,
    index: &mut HashMap<(String, String), usize>,
    site: &Value,
    frames: &[(String, String)],
) {
    let (function, location) = primary(frames);
    let unresolved = function == "?"
        || function.rsplit_once("+0x").is_some_and(|(_, offset)| {
            !offset.is_empty() && offset.bytes().all(|c| c.is_ascii_hexdigit())
        });
    let position = *index
        .entry((function.clone(), location.clone()))
        .or_insert_with(|| {
            merged.push(obj! {
                "function" => function,
                "location" => location,
                "unresolved" => unresolved,
                "subsystem" => &site["subsystem"],
                "live_bytes" => 0,
                "recent_bytes" => 0,
                "samples" => 0,
                "oldest_age_s" => 0,
                "chains" => Value::List(Vec::new()),
            });
            merged.len() - 1
        });
    let row = &mut merged[position];

    for key in ["live_bytes", "recent_bytes", "samples"] {
        let total = num::add(&row[key], &site[key]);
        row.set(key, total);
    }

    if num::cmp(&site["oldest_age_s"], &row["oldest_age_s"]).is_gt() {
        row.set("oldest_age_s", site["oldest_age_s"].clone());
    }

    let chains = row
        .as_dict_mut()
        .and_then(|dict| dict.get_mut("chains"))
        .and_then(Value::as_list_mut);

    if let Some(chains) = chains.filter(|chains| chains.len() < 2) {
        chains.push(Value::from(chain(frames, FRAMES_SHOWN)));
    }
}

/// Request the names of the call chains in `heap`; `None` when a field is missing.
pub fn locate_sites(
    heap: &Value,
    modules: Option<&Value>,
    requests: &mut Requests,
) -> Option<Located> {
    let wanted: BTreeSet<String> = heap["sites"]
        .items()
        .iter()
        .flat_map(|site| {
            site["frames"]
                .items()
                .iter()
                .map(|frame| frame.s().to_owned())
        })
        .collect();
    let wanted: Vec<String> = wanted.into_iter().collect();

    if wanted.is_empty() {
        return Some(Located::default());
    }

    Some(locate(&wanted, modules?, requests))
}

/// The heap sites of a snapshot with their names; `None` when a field is missing.
pub fn heap_sites(heap: &Value, located: Located, answers: &Answers) -> Option<Value> {
    let empty = Value::Dict(Dict::new());
    let heap = if heap.truthy() { heap } else { &empty };
    let sites = heap["sites"].items();
    let names = located.resolve(answers);
    let mut merged = Vec::new();
    let mut index = HashMap::new();

    for site in sites {
        if !site.has("frames") {
            return None;
        }

        let frames: Vec<(String, String)> = site["frames"]
            .items()
            .iter()
            .flat_map(|frame| {
                names
                    .get(frame.s())
                    .cloned()
                    .unwrap_or_else(|| vec![("?".into(), "?".into())])
            })
            .collect();
        merge_site(&mut merged, &mut index, site, &frames);
    }

    // perf-ok: stable order matters (ties keep input order)
    merged.sort_by(|left, right| {
        (-left["live_bytes"].f())
            .partial_cmp(&-right["live_bytes"].f())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let or = |key: &str, fallback: Value| {
        if heap.has(key) {
            heap[key].clone()
        } else {
            fallback
        }
    };

    let status = match (&heap["live_samples"], &heap["enabled"]) {
        (Value::Int(n), _) if *n > 0 => "sampled",
        (_, Value::Bool(false)) => "disabled",
        (Value::Int(0), Value::Bool(true)) => "no_live_samples",
        _ => "unknown",
    };
    Some(obj! {
        "sample_status" => status,
        "mean_bytes" => &heap["mean_bytes"],
        "running_s" => &heap["running_s"],
        "live_samples" => &heap["live_samples"],
        "dropped" => &heap["dropped"],
        "enabled" => &heap["enabled"],
        "estimated_live_bytes" => &heap["estimated_live_bytes"],
        "by_subsystem" => or("by_subsystem", Value::Dict(Dict::new())),
        "top" => merged,
    })
}

#[test]
fn module_offsets_are_not_resolved_allocation_sites() {
    let mut merged = Vec::new();
    let mut index = HashMap::new();
    let site = obj! {"live_bytes" => 20,"recent_bytes" => 10,"samples" => 1,"oldest_age_s" => 1};
    for frame in ["files+0x1234", "?", "files::view"] {
        merge_site(
            &mut merged,
            &mut index,
            &site,
            &[(frame.into(), "?".into())],
        );
    }
    assert!(merged[0]["unresolved"].truthy());
    assert!(merged[1]["unresolved"].truthy());
    assert!(!merged[2]["unresolved"].truthy());
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn no_live_samples_do_not_establish_zero_retention() {
    for (data, status) in [
        (
            obj! {"enabled"=>true,"live_samples"=>0,"estimated_live_bytes"=>0},
            "no_live_samples",
        ),
        (obj! {"enabled"=>false,"live_samples"=>0}, "disabled"),
        (obj! {"enabled"=>true}, "unknown"),
        (
            obj! {"enabled"=>true,"live_samples"=>29,"estimated_live_bytes"=>38000000},
            "sampled",
        ),
    ] {
        let located = locate_sites(&data, None, &mut Requests::default()).unwrap();
        let row = heap_sites(&data, located, &Answers::default()).unwrap();
        assert_eq!(row["sample_status"].s(), status);
        assert_eq!(super::missing_samples(&row).is_none(), status == "sampled");
        if status == "no_live_samples" {
            let text = crate::memory_components::markdown(&Value::List(vec![row])).join(" ");
            assert!(text.contains("retained bytes unknown"));
            assert!(!text.contains("0.0 MiB"));
        }
    }
}
