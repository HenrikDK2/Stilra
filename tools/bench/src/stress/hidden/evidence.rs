//! Durable workload progress; all observations remain readable after a later failure.

use super::super::{Options, scene::Scene};
use super::proof::Stage;
use crate::common::{Result, json::Json};
use std::fs;
use std::path::PathBuf;

pub(super) const SETTLE_MS: u64 = 2000;
pub(super) const IDLE_MS: u64 = 2000;
pub(super) const BUFFER_SIZE: &str = "1280x720";

pub(super) struct Evidence {
    pub(super) path: PathBuf,
    pub(super) clients: Vec<u32>,
    pub(super) exited: Vec<u32>,
    pub(super) renderer: Json,
    pub(super) errors: Vec<String>,
    requested: usize,
    size: String,
    scale: String,
    perf: bool,
    node: Option<String>,
    stage: Option<&'static str>,
    status: &'static str,
    completed: Vec<&'static str>,
    observations: Vec<String>,
    confirmations: Vec<String>,
}

fn quote(text: &str) -> String {
    Json::Str(text.into()).write()
}

impl Evidence {
    pub(super) fn new(options: &Options) -> Result<Self> {
        let evidence = Self {
            path: options.out.join("hidden-workspace.json"),
            clients: vec![],
            exited: vec![],
            renderer: super::renderer::inspect("", options.render_node.as_deref()).json,
            errors: vec![],
            requested: options.mix.windows,
            size: options.size.clone(),
            scale: options.scale.clone(),
            perf: options.perf,
            node: options
                .render_node
                .as_ref()
                .map(|p| p.display().to_string()),
            stage: Some("setup"),
            status: "running",
            completed: vec![],
            observations: vec![],
            confirmations: vec![],
        };
        evidence.save()?;
        Ok(evidence)
    }

    pub(super) fn begin(&mut self, stage: Stage) -> Result<()> {
        self.stage = Some(stage.name());
        self.save()
    }

    pub(super) fn observe(&mut self, stage: Stage, scene: &Scene) -> Result<()> {
        self.completed.push(stage.name());
        self.observations.push(observation(stage, scene));
        self.stage = None;
        self.save()
    }

    pub(super) fn finish(&mut self, failure: Option<&str>) -> Result<()> {
        if let Some(error) = failure {
            self.status = "failed";
            self.stage.get_or_insert("finalize");
            self.errors.push(error.into());
        } else {
            self.status = "complete";
            self.stage = None;
        }
        self.save()
    }

    pub(super) fn confirmed(&mut self, stage: Stage, start: i64, end: i64) -> Result<()> {
        self.confirmations.push(format!(
            "{{\"stage\":{},\"start_ns\":{start},\"end_ns\":{end},\"basis\":\"key send to confirmed headless scene, including dump overhead\"}}",
            quote(stage.name())
        ));
        self.save()
    }

    pub(super) fn save(&self) -> Result<()> {
        let text = self.json();
        let temporary = self.path.with_extension("json.partial");
        fs::write(&temporary, text)
            .and_then(|()| fs::rename(&temporary, &self.path))
            .map_err(|error| format!("hidden-workspace evidence {}: {error}", self.path.display()))
    }

    fn json(&self) -> String {
        let completed = self
            .completed
            .iter()
            .map(|name| quote(name))
            .collect::<Vec<_>>()
            .join(",");
        let errors = self
            .errors
            .iter()
            .map(|error| quote(error))
            .collect::<Vec<_>>()
            .join(",");
        let stage = self.stage.map(quote).unwrap_or("null".into());
        let node = self.node.as_deref().map(quote).unwrap_or("null".into());
        format!(
            concat!(
                "{{\"schema_version\":1,\"mode\":\"hidden-workspace\",\"status\":{},",
                "\"requested_windows\":{},\"shown_workspace\":1,\"hidden_workspace\":2,",
                "\"output_size\":{},\"output_scale\":{},\"perf\":{},",
                "\"backend\":\"headless\",\"requested_render_node\":{node},\"renderer\":{},",
                "\"fixture\":{{\"command\":\"wm-bench surface still hidden-workspace\",",
                "\"buffer_type\":\"shm\",\"buffer_size\":\"{BUFFER_SIZE}\",\"buffer_scale\":2,\"content\":\"terminal\"}},",
                "\"settle_ms\":{SETTLE_MS},\"idle_ms\":{IDLE_MS},",
                "\"client_pids\":{:?},\"exited_client_pids\":{:?},",
                "\"completed_phases\":[{completed}],\"observations\":[{}],",
                "\"scene_confirmations\":[{}],",
                "\"failed_stage\":{stage},\"errors\":[{errors}]}}\n"
            ),
            quote(self.status),
            self.requested,
            quote(&self.size),
            quote(&self.scale),
            self.perf,
            self.renderer.write(),
            self.clients,
            self.exited,
            self.observations.join(","),
            self.confirmations.join(","),
            node = node,
            BUFFER_SIZE = BUFFER_SIZE,
            SETTLE_MS = SETTLE_MS,
            IDLE_MS = IDLE_MS,
            completed = completed,
            stage = stage,
            errors = errors
        )
    }
}

fn observation(stage: Stage, scene: &Scene) -> String {
    let windows = scene
        .windows
        .iter()
        .map(|(id, window)| {
            format!(
                "{{\"id\":{id},\"workspace\":{},\"rect\":{:?},\"floating\":{},\"fullscreen\":{}}}",
                window.workspace, window.rect, window.floating, window.fullscreen
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"stage\":{},\"frame\":{},\"workspace\":{},\"focus\":{},\"windows\":[{windows}]}}",
        quote(stage.name()),
        scene.frame,
        scene.workspace,
        scene.focus
    )
}
