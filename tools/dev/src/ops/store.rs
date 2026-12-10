//! Lead state files `.target/lead/state/{tasks,facts}.json` plus the `events.jsonl` history, under
//! one flock. Formats match the Python store byte for byte (`indent=1`, sorted keys).

use super::{clock, lead_git, pyjson};
use crate::common::{Result, json::Json};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const DIR: &str = ".target/lead/state";
pub const TERMINAL: [&str; 2] = ["merged", "cancelled"];
const STATUSES: [&str; 12] = [
    "planned",
    "running",
    "done",
    "review",
    "queued",
    "merged",
    "failed",
    "conflict",
    "blocked",
    "waiting",
    "stalled",
    "cancelled",
];
const LIST_FIELDS: [&str; 2] = ["deps", "notify"];

pub struct Store {
    pub root: PathBuf,
    dir: PathBuf,
    now: u64,
    _lock: File,
    pub tasks: Json,
    pub facts: Json,
    changes: Vec<Json>,
}

impl Store {
    pub fn open(root: &Path, now: u64) -> Result<Store> {
        let dir = root.join(DIR);
        fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("lock"))
            .map_err(|error| error.to_string())?;
        lock.lock().map_err(|error| error.to_string())?;
        let mut store = Store {
            root: root.to_path_buf(),
            now,
            _lock: lock,
            tasks: Json::Obj(Vec::new()),
            facts: Json::Obj(Vec::new()),
            changes: Vec::new(),
            dir,
        };

        store.tasks = store.load("tasks.json");
        store.facts = store.load("facts.json");

        Ok(store)
    }

    pub fn load(&self, name: &str) -> Json {
        fs::read_to_string(self.dir.join(name))
            .ok()
            .and_then(|text| Json::parse(&text).ok())
            .unwrap_or(Json::Obj(Vec::new()))
    }

    pub fn save(&self, name: &str, data: &Json) -> Result<()> {
        let tmp = self.dir.join(format!("{name}.tmp"));
        let text = pyjson::dumps(data, Some(1), true) + "\n";
        fs::write(&tmp, text).map_err(|error| error.to_string())?;

        fs::rename(&tmp, self.dir.join(name)).map_err(|error| error.to_string())
    }

    /// Write both files and the change history (Python: only on a clean exit).
    pub fn commit(self) -> Result<()> {
        self.save("tasks.json", &self.tasks)?;
        self.save("facts.json", &self.facts)?;
        let mut file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.dir.join("events.jsonl"))
            .map_err(|error| error.to_string())?;
        let rows: String = self
            .changes
            .iter()
            .map(|change| pyjson::dumps(change, None, true) + "\n")
            .collect();

        file.write_all(rows.as_bytes())
            .map_err(|error| error.to_string())
    }

    fn log(&mut self, (kind, key): (&str, &str), field: &str, old: Json, new: Json, by: &str) {
        let entry = [
            ("ts", pyjson::text(&clock::iso(self.now))),
            ("kind", pyjson::text(kind)),
            ("key", pyjson::text(key)),
            ("field", pyjson::text(field)),
            ("old", old),
            ("new", new),
            ("by", pyjson::text(by)),
        ];
        self.changes.push(Json::Obj(
            entry.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        ));
    }

    /// Update task `tid` (created on first use); returns the changed fields.
    pub fn set_task(
        &mut self,
        tid: &str,
        by: &str,
        fields: &[(String, Json)],
    ) -> Result<Vec<String>> {
        if pyjson::member(&self.tasks, tid).is_none() {
            let fresh = Json::parse(r#"{"status":"planned","deps":[],"notify":[]}"#)?;
            pyjson::set(&mut self.tasks, tid, fresh);
        }

        let mut task = pyjson::member(&self.tasks, tid)
            .cloned()
            .unwrap_or(Json::Null);
        let mut changed = Vec::new();

        for (field, given) in fields {
            let mut value = given.clone();

            if LIST_FIELDS.contains(&field.as_str())
                && let Some(text) = given.as_str()
            {
                let mut parts: Vec<&str> = text.split(',').filter(|p| !p.is_empty()).collect();
                parts.sort_unstable();
                value = Json::Arr(parts.into_iter().map(pyjson::text).collect());
            }

            if field == "status" && !STATUSES.contains(&value.as_str().unwrap_or("")) {
                return Err(format!("unknown status {}", python_repr(&value)));
            }

            if field == "started"
                && let Some(text) = value.as_str()
            {
                let number: i64 = text.trim().parse().map_err(|_| {
                    format!(
                        "invalid literal for int() with base 10: {}",
                        python_repr(&value)
                    )
                })?;
                value = pyjson::int(number);
            }

            if field == "status"
                && value.as_str() == Some("running")
                && pyjson::member(&task, "started").is_none()
            {
                #[expect(clippy::cast_possible_wrap, reason = "seconds fit")]
                pyjson::set(&mut task, "started", pyjson::int(self.now as i64));
            }

            let old = pyjson::member(&task, field).cloned();

            if old.as_ref() != Some(&value) {
                self.log(
                    ("task", tid),
                    field,
                    old.unwrap_or(Json::Null),
                    value.clone(),
                    by,
                );
                pyjson::set(&mut task, field, value);
                changed.push(field.clone());
            }
        }

        pyjson::set(&mut self.tasks, tid, task);

        Ok(changed)
    }

    /// Record a fact or decision, optionally citing a file blob.
    pub fn set_fact(
        &mut self,
        key: &str,
        text: &str,
        source: Option<&str>,
        decision: bool,
    ) -> Result<Json> {
        let old = pyjson::member(&self.facts, key)
            .cloned()
            .unwrap_or(Json::Obj(Vec::new()));
        let old_text = pyjson::member(&old, "text")
            .and_then(Json::as_str)
            .map(str::to_string);
        let version = pyjson::member(&old, "version")
            .and_then(Json::as_f64)
            .unwrap_or(0.0)
            + f64::from(u8::from(old_text.as_deref() != Some(text)));
        let mut fact = Json::Obj(Vec::new());
        pyjson::set(&mut fact, "text", pyjson::text(text));
        pyjson::set(
            &mut fact,
            "kind",
            pyjson::text(if decision { "decision" } else { "fact" }),
        );
        pyjson::set(&mut fact, "valid", Json::Bool(true));
        pyjson::set(&mut fact, "version", Json::Num(version));
        pyjson::set(&mut fact, "ts", pyjson::text(&clock::iso(self.now)));

        if let Some(source) = source {
            let (path, _, commit) = partition(source, '@');
            let commit = lead_git::quiet(
                &self.root,
                &["rev-parse", if commit.is_empty() { "HEAD" } else { commit }],
            );
            let blob = lead_git::quiet(&self.root, &["rev-parse", &format!("{commit}:{path}")]);

            if blob.is_empty() {
                let shown: String = commit.chars().take(12).collect();

                return Err(format!(
                    "{path} not in {}",
                    if shown.is_empty() { "HEAD" } else { &shown }
                ));
            }

            let cited = [
                ("path", path),
                ("commit", commit.as_str()),
                ("blob", blob.as_str()),
            ];
            pyjson::set(
                &mut fact,
                "source",
                Json::Obj(
                    cited
                        .iter()
                        .map(|(k, v)| ((*k).to_string(), pyjson::text(v)))
                        .collect(),
                ),
            );
        }

        self.log(
            ("fact", key),
            "text",
            old_text.map_or(Json::Null, |t| pyjson::text(&t)),
            pyjson::text(text),
            "lead",
        );
        pyjson::set(&mut self.facts, key, fact.clone());

        Ok(fact)
    }

    /// Mark facts stale whose cited blob differs at `reference`; returns the newly stale keys.
    pub fn check(&mut self, reference: &str) -> Vec<String> {
        let mut keys: Vec<String> = self.facts.fields().iter().map(|(k, _)| k.clone()).collect();
        keys.sort();
        let mut stale = Vec::new();

        for key in keys {
            let Some(fact) = pyjson::member(&self.facts, &key).cloned() else {
                continue;
            };

            let source = pyjson::member(&fact, "source");

            if source.is_none()
                || pyjson::member(&fact, "valid").and_then(Json::as_bool) != Some(true)
            {
                continue;
            }

            let source = source.cloned().unwrap_or(Json::Null);
            let path = pyjson::text_of(source.get("path"));
            let found = lead_git::quiet(&self.root, &["rev-parse", &format!("{reference}:{path}")]);

            if found != pyjson::text_of(source.get("blob")) {
                let mut changed = fact.clone();
                pyjson::set(&mut changed, "valid", Json::Bool(false));
                pyjson::set(&mut self.facts, &key, changed);
                self.log(
                    ("fact", &key),
                    "valid",
                    Json::Bool(true),
                    Json::Bool(false),
                    "check",
                );
                stale.push(key);
            }
        }

        stale
    }
}

/// Python `str.partition`.
pub fn partition(text: &str, separator: char) -> (&str, &str, &str) {
    match text.split_once(separator) {
        Some((head, tail)) => (head, &text[head.len()..=head.len()], tail),
        None => (text, "", ""),
    }
}

fn python_repr(value: &Json) -> String {
    format!(
        "'{}'",
        value.as_str().unwrap_or_default().replace('\'', "\\'")
    )
}
