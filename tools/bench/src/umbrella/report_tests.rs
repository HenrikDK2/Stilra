//! Markdown parity with the Python report on a recorded data set.

use super::latency::LatencyRun;
use super::report::{assemble, collect_sections};
use crate::common::json::Json;

const DATA: &str = include_str!("testdata/data.json");
const GOLDEN: &str = include_str!("testdata/golden.md");

fn load(text: &str) -> (bool, String, String, Vec<LatencyRun>, Json) {
    let data = Json::parse(text).unwrap();
    let runs = data
        .get("runs")
        .items()
        .iter()
        .map(|run| LatencyRun {
            name: run.get("name").as_str().unwrap().to_owned(),
            result: run.get("result").clone(),
        })
        .collect();
    let quick = data.get("quick").as_bool().unwrap();
    let size = data.get("size").as_str().unwrap().to_owned();
    let revision = data.get("revision").as_str().unwrap().to_owned();

    (quick, size, revision, runs, data)
}

/// Sections after the title and machine summary equal the Python output byte for byte.
#[test]
fn sections_match_python_golden() {
    let (_, _, _, runs, data) = load(DATA);
    let head = ["T".to_owned(), "M".to_owned()];
    let sections = assemble(
        head,
        &runs,
        data.get("resources"),
        data.get("desktop").items(),
    );
    let text = sections.unwrap().join("\n\n") + "\n";

    assert_eq!(text, GOLDEN);
}

/// Whole report on the live machine: STILRA_S12M_DATA in, STILRA_S12M_OUT written for `cmp`.
#[test]
#[ignore = "needs the Python dump from .target/s12m"]
fn dump_for_cmp() {
    let input = std::env::var("STILRA_S12M_DATA").unwrap();
    let output = std::env::var("STILRA_S12M_OUT").unwrap();
    let (quick, size, revision, runs, data) = load(&std::fs::read_to_string(input).unwrap());
    let desktop = data.get("desktop").items();
    let sections = collect_sections(
        quick,
        &size,
        &revision,
        &runs,
        data.get("resources"),
        desktop,
    );

    std::fs::write(output, sections.unwrap().join("\n\n") + "\n").unwrap();
}
