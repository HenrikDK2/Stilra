//! Per-agent state file of the `hook-token` command: refusals already made and files read.

use crate::common::json::Json;
use crate::common::sha256::sha256;
use std::collections::BTreeMap;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone, PartialEq)]
pub struct State {
    /// Refusal key to 1 (refused once) or 2 (always allowed now).
    pub once: BTreeMap<String, i64>,
    /// Read key (`[path, offset, limit]` as JSON) to (file stamp, time of day).
    pub reads: BTreeMap<String, (String, String)>,
}

impl State {
    /// An unreadable or damaged file is an empty state.
    pub fn load(path: &Path) -> Self {
        let json = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| Json::parse(&text).ok())
            .unwrap_or(Json::Null);
        let once = json
            .get("once")
            .fields()
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_f64()? as i64)))
            .collect();
        let reads = json
            .get("reads")
            .fields()
            .iter()
            .filter_map(|(k, v)| {
                let stamp = v.get("stamp").as_str()?.to_string();

                Some((k.clone(), (stamp, v.get("at").as_str()?.to_string())))
            })
            .collect();

        Self { once, reads }
    }

    pub fn save(&self, path: &Path) {
        let once = self
            .once
            .iter()
            .map(|(k, v)| (k.clone(), Json::Num(*v as f64)))
            .collect();
        let reads = self
            .reads
            .iter()
            .map(|(k, (stamp, at))| {
                let entry = vec![
                    ("stamp".to_string(), Json::Str(stamp.clone())),
                    ("at".to_string(), Json::Str(at.clone())),
                ];

                (k.clone(), Json::Obj(entry))
            })
            .collect();
        let doc = Json::Obj(vec![
            ("once".to_string(), Json::Obj(once)),
            ("reads".to_string(), Json::Obj(reads)),
        ]);
        let tmp = path.with_extension(format!("json.{}", std::process::id()));

        if std::fs::write(&tmp, doc.write()).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }

    /// True when `key` is refused now; the repeat passes (and, if `forever`, every later call).
    pub fn refuse_once(&mut self, key: &str, forever: bool) -> bool {
        match self.once.get(key).copied() {
            Some(2) => false,
            Some(n) if n != 0 => {
                self.once
                    .insert(key.to_string(), if forever { 2 } else { 0 });

                false
            }
            _ => {
                self.once.insert(key.to_string(), 1);

                true
            }
        }
    }
}

/// State file per agent context (session, subagent, transcript); `None` when unidentifiable.
pub fn state_path(data: &Json, root: &Path) -> Option<PathBuf> {
    data.get("session_id").as_str().filter(|s| !s.is_empty())?;

    let ident = ["session_id", "agent_id", "transcript_path"]
        .iter()
        .map(|k| data.get(k).as_str().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("|");
    let uid = std::fs::metadata("/proc/self").map_or(0, |m| m.uid());
    let dir = root.join(format!("stilra-claude-{uid}"));

    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .ok()?;

    Some(dir.join(format!("{}.json", &sha256(ident.as_bytes())[..16])))
}
