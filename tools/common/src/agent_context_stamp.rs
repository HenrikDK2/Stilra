//! Session-local delivery state. No prompt or source text is stored.

use super::Role;
use crate::{Result, sha256};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct Stamp {
    pub(super) role: Option<Role>,
    pub(super) active: bool,
    pub(super) assigned: bool,
    pub(super) rules: String,
    pub(super) work: String,
}

pub(super) fn stamp_path(root: &Path, session: &str) -> Option<PathBuf> {
    (!session.is_empty()).then(|| {
        root.join(".target/agent-context")
            .join(sha256::hex(session.as_bytes()))
    })
}

pub(super) fn read_stamp(path: Option<&Path>) -> Stamp {
    let Some(raw) = path.and_then(|path| fs::read_to_string(path).ok()) else {
        return Stamp::default();
    };

    let mut fields = raw.split_whitespace();

    Stamp {
        role: fields.next().and_then(Role::parse),
        active: fields.next() == Some("handoff"),
        rules: fields.next().unwrap_or("").to_string(),
        work: fields.next().unwrap_or("").to_string(),
        assigned: fields.next() == Some("assigned"),
    }
}

pub(super) fn save(path: &Path, role: Role, stamp: &Stamp) -> Result<()> {
    let parent = path.parent().ok_or("missing context directory")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mode = if stamp.active { "handoff" } else { "task" };
    let authority = if stamp.assigned { "assigned" } else { "auto" };
    fs::write(
        &temp,
        format!(
            "{} {mode} {} {} {authority}\n",
            role.name(),
            stamp.rules,
            stamp.work
        ),
    )
    .map_err(|e| e.to_string())?;

    fs::rename(&temp, path).map_err(|e| e.to_string())
}
