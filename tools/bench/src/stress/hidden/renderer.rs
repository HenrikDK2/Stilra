//! Renderer evidence comes from WM selection records, never from a requested node alone.

#[cfg(test)]
mod tests;

use crate::common::{Result, json::Json};
use crate::session::Session;
use std::fs::{self, File};
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub(super) struct Capture {
    pub(super) path: PathBuf,
    reader: JoinHandle<Result<()>>,
    finished: Receiver<()>,
}

impl Capture {
    pub(super) fn start(session: &mut Session, out: &Path) -> Result<Self> {
        let reader = session
            .wm_stderr
            .take()
            .ok_or("missing compositor diagnostic stream")?;
        Self::read(reader, out)
    }

    fn read(mut reader: impl std::io::Read + Send + 'static, out: &Path) -> Result<Self> {
        let path = out.join("hidden-workspace.wm.log");
        let mut file = File::create(&path).map_err(|e| e.to_string())?;
        let (sender, finished) = mpsc::channel();
        let task = std::thread::spawn(move || {
            let result = std::io::copy(&mut reader, &mut file)
                .map(drop)
                .map_err(|e| e.to_string());
            let _ = sender.send(());
            result
        });
        Ok(Self {
            path,
            reader: task,
            finished,
        })
    }

    pub(super) fn selection(&self, node: Option<&Path>) -> Result<Observation> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let text = fs::read_to_string(&self.path).map_err(|e| e.to_string())?;
            let observed = inspect(&text, node);
            if observed.found || Instant::now() >= deadline {
                return Ok(observed);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Call after dropping the session, so every owned stderr writer has exited.
    pub(super) fn finish(self) -> Result<String> {
        self.finish_wait(Duration::from_secs(8))
    }

    fn finish_wait(self, timeout: Duration) -> Result<String> {
        self.finished.recv_timeout(timeout).map_err(|error| {
            format!("compositor log did not close after session cleanup: {error}")
        })?;
        self.reader
            .join()
            .map_err(|_| "compositor log reader panicked")??;
        fs::read_to_string(&self.path).map_err(|e| e.to_string())
    }
}

pub(super) fn validate_node(node: &Path) -> Result<()> {
    let metadata =
        fs::metadata(node).map_err(|e| format!("requested render node {}: {e}", node.display()))?;
    if !metadata.file_type().is_char_device() {
        return Err(format!(
            "requested render node {} is not a character device",
            node.display()
        ));
    }
    Ok(())
}

pub(super) struct Observation {
    pub(super) json: Json,
    pub(super) error: Option<String>,
    found: bool,
}

impl Observation {
    pub(super) fn incomplete(mut self, error: String) -> Self {
        if let Json::Obj(fields) = &mut self.json {
            for (name, value) in fields {
                match name.as_str() {
                    "hardware_verified" => *value = Json::Bool(false),
                    "error" => *value = Json::Str(error.clone()),
                    _ => {}
                }
            }
        }
        self.error = Some(error);
        self
    }
}

fn field(line: &str, name: &str) -> Option<String> {
    let value = line.split_once(&format!(" {name}="))?.1;
    if !value.starts_with('"') {
        return value.split_whitespace().next().map(str::to_owned);
    }
    let mut escaped = false;
    for (index, ch) in value.char_indices().skip(1) {
        if ch == '"' && !escaped {
            return Json::parse(&value[..=index])
                .ok()?
                .as_str()
                .map(str::to_owned);
        }
        escaped = ch == '\\' && !escaped;
    }
    None
}

fn software_device(name: &str) -> bool {
    ["llvmpipe", "lavapipe", "swiftshader"]
        .iter()
        .any(|marker| {
            name.as_bytes()
                .windows(marker.len())
                .any(|window| window.eq_ignore_ascii_case(marker.as_bytes()))
        })
}

pub(super) fn inspect(text: &str, node: Option<&Path>) -> Observation {
    let hardware = node.is_some();
    let lines: Vec<_> = text
        .lines()
        .filter(|line| line.contains(" component=wm "))
        .collect();
    let selected: Vec<_> = lines
        .iter()
        .copied()
        .filter(|line| {
            line.contains(" category=renderer ") && line.ends_with(" msg=Vulkan device selected")
        })
        .collect();
    let device = selected.last().and_then(|line| field(line, "device"));
    let driver = selected.last().and_then(|line| field(line, "driver"));
    let loader = selected.last().and_then(|line| field(line, "loader"));
    let software_count = selected
        .iter()
        .filter(|line| field(line, "device").is_some_and(|name| software_device(&name)))
        .count();
    let software = software_count > 0;
    let fallback = lines
        .iter()
        .any(|line| line.contains(" category=renderer ") && line.contains("composing on lavapipe"));
    let malformed = selected.iter().any(|line| {
        field(line, "renderer").as_deref() != Some("vulkan")
            || field(line, "backend").as_deref() != Some("headless")
            || field(line, "device").is_none_or(|value| value.trim().is_empty())
            || field(line, "driver").is_none_or(|value| value.trim().is_empty())
    });
    let lost = lines
        .iter()
        .any(|line| line.contains(" category=logger ") && line.contains(" msg=log queue full"));
    let error = if selected.is_empty() {
        Some("renderer selection evidence unavailable in compositor log".into())
    } else if malformed || lost {
        Some("renderer selection evidence incomplete or diagnostic records lost".into())
    } else if hardware && (software || fallback) {
        Some(
            "requested hardware renderer fell back to software; hardware measurement unavailable"
                .into(),
        )
    } else if !hardware && software_count != selected.len() {
        Some("default hidden-workspace run did not consistently observe a software renderer".into())
    } else {
        None
    };
    let optional = |value: Option<String>| value.map_or(Json::Null, Json::Str);
    let json = Json::Obj(vec![
        (
            "requested_mode".into(),
            Json::Str(if hardware { "vulkan" } else { "software" }.into()),
        ),
        (
            "requested_render_node".into(),
            optional(node.map(|path| path.display().to_string())),
        ),
        ("observed_device".into(), optional(device)),
        ("observed_driver".into(), optional(driver)),
        ("observed_loader".into(), optional(loader)),
        (
            "hardware_verified".into(),
            Json::Bool(hardware && error.is_none()),
        ),
        ("software_observed".into(), Json::Bool(software)),
        (
            "evidence_source".into(),
            Json::Str("hidden-workspace.wm.log".into()),
        ),
        (
            "selection_records".into(),
            Json::Arr(
                selected
                    .iter()
                    .map(|line| Json::Str((*line).into()))
                    .collect(),
            ),
        ),
        ("error".into(), optional(error.clone())),
    ]);
    Observation {
        json,
        error,
        found: !selected.is_empty(),
    }
}
