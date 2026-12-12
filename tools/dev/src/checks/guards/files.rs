//! Nothing stored in git that is evidence: images, frame dumps, profile bundles, plan docs.
//!
//! Frames go to `<target>/journey-shots/` and stay out of git. Product assets and decoder test
//! inputs are named below with the reason; everything else fails. Scratch plans stay untracked.

use crate::common::rx::re;
use crate::common::{Result, git, repo};
use std::path::Path;

const EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "bmp", "ppm", "pgm", "pnm", "tga", "avif", "tif", "tiff",
    "raw", "rgba", "bgra", "yuv", "dump", "dmp", "zip", "trace", "mp4", "webm", "mkv", "mov",
];
const DOCUMENTS: &[&str] = &["md", "txt", "rst", "org"];

/// Tracked files or directories (prefix) that may match: path, reason.
const ALLOWED: &[(&str, &str)] = &[
    (
        "libs/toolkit/image/tests/images/",
        "decoder inputs: the test needs the encoded bytes",
    ),
    (
        "packages/wm/wm-wallpaper/tests/images/",
        "wallpaper decoder inputs: the test needs the encoded bytes",
    ),
    (
        "scripts/fixtures/demo-wallpaper.png",
        "wallpaper the dev session installs for the demo desktop",
    ),
];

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map_or(String::new(), |(_, extension)| extension.to_lowercase())
}

fn is_plan_document(name: &str) -> bool {
    let words = re(r"(?i)(?:^|[-_ .])(?:plans?|decisions?|adrs?|roadmap)(?:[-_ .]|$)");
    let stem = name.rsplit('/').next().unwrap_or(name);
    let directory = name
        .split('/')
        .rev()
        .skip(1)
        .any(|part| ["plans", "decisions", "adr"].contains(&part));
    let document = DOCUMENTS.contains(&extension(name).as_str());

    directory || (document && words.is_match(stem))
}

pub fn check() -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let mut used = vec![false; ALLOWED.len()];
    let names = git::working_files(&[])?;

    for name in names.iter().filter(|name| Path::new(name).is_file()) {
        problems.extend(repo::layout_problem(name));

        if EXTENSIONS.contains(&extension(name).as_str()) {
            match ALLOWED
                .iter()
                .position(|(prefix, _)| name.starts_with(prefix))
            {
                Some(index) => used[index] = true,
                None => problems.push(format!(
                    "{name}: stored image, dump or bundle; evidence stays out of git"
                )),
            }
        }

        if is_plan_document(name) {
            problems.push(format!(
                "{name}: scratch plans stay untracked; record decisions in the active handoff"
            ));
        }
    }

    for ((prefix, _), used) in ALLOWED.iter().zip(&used) {
        if !used {
            problems.push(format!(
                "allowlist entry {prefix} matches no file; remove it"
            ));
        }
    }

    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::is_plan_document;

    #[test]
    fn stored_plan_documents_are_flagged() {
        assert!(is_plan_document("notes/refactor-plan.md"));
        assert!(is_plan_document("notes/decisions/0001.md"));
        assert!(is_plan_document(".agents/plan-refactor.md"));
        assert!(!is_plan_document("packages/wm/wm-kms/src/plan.rs"));
    }
}
