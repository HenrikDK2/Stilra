//! Validate the hidden-workspace capture of the HEAD stress workload.

use super::HIDDEN_PHASES;
use crate::ensure;
use crate::jv::{Field, check, checks, n, parse_file, s, same, show, strings};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use stilra_tool_common::Result;
use stilra_tool_common::json::Json;

fn ids(row: &Json) -> Result<Vec<u64>> {
    row.at("windows")?
        .list()?
        .iter()
        .map(|window| window.at("id")?.uint())
        .collect()
}

fn clients(data: &Json) -> Result<()> {
    let ours: BTreeSet<u64> = data
        .at("client_pids")?
        .list()?
        .iter()
        .map(|pid| pid.uint())
        .collect::<Result<_>>()?;
    let exited: BTreeSet<u64> = data
        .at("exited_client_pids")?
        .list()?
        .iter()
        .map(|pid| pid.uint())
        .collect::<Result<_>>()?;
    let counts = (
        data.at("client_pids")?.list()?.len(),
        data.at("exited_client_pids")?.list()?.len(),
    );
    ensure!(
        counts == (20, 20) && ours.len() == 20 && !ours.contains(&0),
        "client pids: {}",
        show(data)
    );
    ensure!(ours == exited, "exited clients differ: {}", show(data));

    Ok(())
}

fn stage_rows(data: &Json) -> Result<Vec<(&str, &Json)>> {
    let rows = data.at("observations")?.list()?;
    let stages: Vec<&str> = rows
        .iter()
        .map(|row| row.at("stage")?.text())
        .collect::<Result<_>>()?;
    ensure!(stages == HIDDEN_PHASES, "observation stages {stages:?}");
    rows.iter()
        .map(|row| Ok((row.at("stage")?.text()?, row)))
        .collect()
}

fn observations(data: &Json) -> Result<()> {
    let rows = stage_rows(data)?;
    let by_stage = |name: &str| {
        rows.iter()
            .find(|(stage, _)| *stage == name)
            .map(|(_, row)| *row)
            .ok_or(format!("no stage {name}"))
    };

    for stage in ["empty baseline", "destroy windows", "final baseline"] {
        let row = by_stage(stage)?;
        checks(
            row,
            &[
                ("windows", Json::Arr(vec![])),
                ("workspace", n(1)),
                ("focus", n(0)),
            ],
        )?;
    }

    let shown = by_stage("show windows")?;
    let identities: BTreeSet<u64> = ids(shown)?.into_iter().collect();
    ensure!(
        identities.len() == 20 && identities.iter().all(|&id| id > 0),
        "window ids: {}",
        show(shown)
    );

    for stage in [
        "show windows",
        "hide workspace",
        "hidden idle",
        "return workspace",
    ] {
        let row = by_stage(stage)?;
        ensure!(
            row.at("windows")?.list()?.len() == 20,
            "{stage} windows: {}",
            show(row)
        );
        ensure!(
            ids(row)?.into_iter().collect::<BTreeSet<_>>() == identities,
            "{stage} ids: {}",
            show(row)
        );
        ensure!(
            same(row.at("windows")?, shown.at("windows")?),
            "{stage} windows changed: {}",
            show(row)
        );

        for window in row.at("windows")?.list()? {
            check(window, "workspace", &n(1))?;
        }

        let hidden = matches!(stage, "hide workspace" | "hidden idle");
        check(row, "workspace", &n(if hidden { 2 } else { 1 }))?;
        let focus = row.at("focus")?.uint()?;
        let wanted = if hidden {
            focus == 0
        } else {
            Some(focus) == shown.at("focus")?.as_f64().map(|f| f as u64)
                && identities.contains(&focus)
        };
        ensure!(wanted, "{stage} focus: {}", show(row));
    }

    rows.iter()
        .try_for_each(|(_, row)| row.at("frame")?.uint().map(drop))
}

fn confirmations(data: &Json) -> Result<()> {
    let rows = data.at("scene_confirmations")?.list()?;
    let stages: Vec<&str> = rows
        .iter()
        .map(|row| row.at("stage")?.text())
        .collect::<Result<_>>()?;
    ensure!(
        stages == ["hide workspace", "return workspace"],
        "confirmation stages {stages:?}"
    );

    for row in rows {
        ensure!(
            row.at("start_ns")?.uint()? <= row.at("end_ns")?.uint()?,
            "interval: {}",
            show(row)
        );
        check(
            row,
            "basis",
            &s("key send to confirmed headless scene, including dump overhead"),
        )?;
    }

    Ok(())
}

fn renderer(data: &Json, log: &Path) -> Result<()> {
    let renderer = data.at("renderer")?;
    let wants = [
        ("requested_mode", s("software")),
        ("requested_render_node", Json::Null),
        ("hardware_verified", Json::Bool(false)),
        ("software_observed", Json::Bool(true)),
        ("error", Json::Null),
        ("evidence_source", s("hidden-workspace.wm.log")),
    ];
    checks(renderer, &wants)?;

    for key in ["observed_device", "observed_driver"] {
        ensure!(
            !renderer.at(key)?.text()?.trim().is_empty(),
            "empty {key}: {}",
            show(renderer)
        );
    }

    let records = renderer.at("selection_records")?.list()?;
    let text =
        std::fs::read_to_string(log).map_err(|error| format!("{}: {error}", log.display()))?;
    ensure!(
        !records.is_empty(),
        "no selection records: {}",
        show(renderer)
    );

    for record in records {
        ensure!(text.contains(record.text()?), "log lacks {}", show(record));
    }

    Ok(())
}

pub fn hidden_evidence(captures: &Path) -> Result<Vec<PathBuf>> {
    let path = captures.join("hidden-workspace.json");
    let data = parse_file(&path)?;
    let wants = [
        ("schema_version", n(1)),
        ("mode", s("hidden-workspace")),
        ("status", s("complete")),
        ("errors", Json::Arr(vec![])),
        ("failed_stage", Json::Null),
        ("requested_windows", n(20)),
        ("shown_workspace", n(1)),
        ("hidden_workspace", n(2)),
        ("completed_phases", strings(&HIDDEN_PHASES)),
    ];
    checks(&data, &wants)?;
    clients(&data)?;
    observations(&data)?;
    confirmations(&data)?;
    let log = captures.join("hidden-workspace.wm.log");
    renderer(&data, &log)?;

    Ok(vec![path, log])
}
