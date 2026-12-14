//! Known instruction sources and one validated in-memory snapshot of each body.

use super::{agent_routes, sha256::Sha256};
use crate::common::{Result, repo};

pub(super) const COMMON: &[&str] = &[
    "AGENTS.md",
    "docs/agents/SHARED.md",
    "docs/development/coding-style.md",
    "docs/development/documentation.md",
    "docs/development/checks.md",
    "docs/vision.md",
];
pub(super) const LEAD: &str = "docs/agents/LEAD.md";
pub(super) const WORKER: &str = "docs/agents/WORKER.md";

pub(super) struct Document {
    pub path: &'static str,
    pub body: String,
    pub sha256: String,
    pub words: usize,
}

pub(super) fn append(documents: &mut Vec<&'static str>, paths: &[&'static str]) {
    for path in paths {
        if !documents.contains(path) {
            documents.push(path);
        }
    }
}

pub(super) fn role_path(role: &str) -> Option<&'static str> {
    match role {
        "lead" => Some(LEAD),
        "worker" => Some(WORKER),
        _ => None,
    }
}

pub(super) fn known(role: &str) -> Vec<&'static str> {
    let mut documents = COMMON.to_vec();

    if let Some(path) = role_path(role) {
        append(&mut documents, &[path]);
    }

    append(&mut documents, &agent_routes::documents());
    documents
}

pub(super) fn read(path: &str) -> Result<String> {
    let full = repo::root().join(path);
    let resolved = full
        .canonicalize()
        .map_err(|error| format!("agent context: required document {path}: {error}"))?;

    if !resolved.starts_with(repo::root()) {
        return Err(format!(
            "agent context: required document {path} leaves the repository"
        ));
    }

    let body = std::fs::read_to_string(&resolved)
        .map_err(|error| format!("agent context: required document {path}: {error}"))?;

    if body.trim().is_empty() {
        return Err(format!("agent context: required document {path} is empty"));
    }

    Ok(body)
}

pub(super) fn fingerprint(bytes: &[u8]) -> String {
    let mut hash = Sha256::default();
    hash.update(bytes);
    hash.hex()
}

pub(super) fn load(paths: &[&'static str]) -> Result<Vec<Document>> {
    paths
        .iter()
        .map(|&path| {
            let body = read(path)?;
            let sha256 = fingerprint(body.as_bytes());
            let words = body.split_whitespace().count();

            Ok(Document {
                path,
                body,
                sha256,
                words,
            })
        })
        .collect()
}
