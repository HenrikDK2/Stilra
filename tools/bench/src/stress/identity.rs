//! Effective workload identity after argument expansion and host fitting.

use super::{Mode, Options};
use crate::common::{Result, json::Json};
use std::fs;

pub(crate) const FILE: &str = "workload.json";

pub(super) fn write(options: &Options) -> Result<()> {
    let count = |value: usize| Json::Num(value as f64);
    let mix = &options.mix;
    let (scale, outputs) = options.journey.map_or_else(
        || (options.scale.clone(), 1),
        |journey| journey.setup(options),
    );
    let shape = Json::Obj(vec![
        ("mode".into(), Json::Str(format!("{:?}", options.mode))),
        (
            "journey".into(),
            options
                .journey
                .map_or(Json::Null, |journey| Json::Str(journey.name().into())),
        ),
        ("size".into(), Json::Str(options.size.clone())),
        ("scale".into(), Json::Str(scale)),
        ("outputs".into(), count(outputs)),
        (
            "mix".into(),
            if options.mode == Mode::Mixed {
                Json::Arr(
                    [
                        mix.windows,
                        mix.firefox,
                        mix.files,
                        mix.terminals,
                        options.workspaces,
                        options.rounds,
                    ]
                    .map(count)
                    .to_vec(),
                )
            } else {
                Json::Null
            },
        ),
        (
            "workloads".into(),
            Json::Arr(
                [
                    options.workloads.panel_services,
                    options.workloads.zerotier,
                    options.workloads.notify_burst,
                    options.probes,
                    options.perf,
                ]
                .map(Json::Bool)
                .to_vec(),
            ),
        ),
        (
            "render_node".into(),
            options
                .render_node
                .as_ref()
                .map_or(Json::Null, |node| Json::Str(node.display().to_string())),
        ),
        (
            "display".into(),
            options.display.as_ref().map_or(Json::Null, |display| {
                Json::Obj(
                    display
                        .env()
                        .into_iter()
                        .map(|(key, value)| (key.to_owned(), Json::Str(value)))
                        .collect(),
                )
            }),
        ),
    ]);
    let path = options.out.join(FILE);
    fs::write(&path, shape.write()).map_err(|error| format!("{}: {error}", path.display()))
}
