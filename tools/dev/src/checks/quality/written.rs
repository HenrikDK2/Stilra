//! Attribute zero-context hunks to authors, counting a moved line only at its old site.
use crate::common::{Result, git, process, repo};
use std::collections::{BTreeMap, BTreeSet};

pub(super) type Written = BTreeMap<String, BTreeSet<usize>>;

struct Addition {
    path: String,
    line: usize,
    text: String,
}

#[derive(Default)]
struct Delta {
    deleted: BTreeMap<String, usize>,
    additions: Vec<Addition>,
}

impl Delta {
    fn parse(&mut self, diff: &str) -> Result<()> {
        let mut path = "";
        let mut next = 0;
        for row in diff.lines() {
            if let Some(name) = row.strip_prefix("+++ ") {
                path = name.trim_end_matches('\t').strip_prefix("b/").unwrap_or("");
            } else if row.starts_with("@@ ") {
                next = row
                    .split_whitespace()
                    .nth(2)
                    .and_then(|side| side.strip_prefix('+'))
                    .and_then(|s| s.split(',').next()?.parse().ok())
                    .ok_or_else(|| format!("check-quality: invalid hunk {row}"))?;
            } else if let Some(code) = row.strip_prefix('+') {
                if path.is_empty() {
                    return Err(
                        "check-quality: cannot resolve a quoted Rust path in the diff".into(),
                    );
                }

                self.additions.push(Addition {
                    path: path.to_owned(),
                    line: next,
                    text: code.trim().to_owned(),
                });
                next += 1;
            } else if let Some(code) = row.strip_prefix('-')
                && !row.starts_with("--- ")
            {
                *self.deleted.entry(code.trim().to_owned()).or_default() += 1;
            }
        }
        Ok(())
    }

    fn written(mut self) -> Written {
        let mut result = Written::new();
        for Addition { path, line, text } in self.additions {
            if let Some(left) = self.deleted.get_mut(&text)
                && *left > 0
            {
                *left -= 1;
                continue;
            }

            let lines = result.entry(path).or_default();
            if text.contains(char::is_alphanumeric) || lines.contains(&line.saturating_sub(1)) {
                lines.insert(line);
            }
        }

        result.retain(|_, lines| !lines.is_empty());
        result
    }
}

fn since(revision: &str) -> Result<Written> {
    let diff = process::stdout(
        "git",
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--ignore-all-space",
            "--unified=0",
            "--inter-hunk-context=0",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            revision,
            "--",
            "*.rs",
        ],
    )?;
    let mut delta = Delta::default();
    delta.parse(std::str::from_utf8(&diff).map_err(|e| e.to_string())?)?;
    let untracked = process::stdout(
        "git",
        &[
            "ls-files",
            "-z",
            "--others",
            "--exclude-standard",
            "--",
            "*.rs",
        ],
    )?;
    for bytes in untracked.split(|b| *b == 0).filter(|name| !name.is_empty()) {
        let path = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
        let source =
            std::fs::read_to_string(repo::root().join(path)).map_err(|e| format!("{path}: {e}"))?;
        delta
            .additions
            .extend(source.lines().enumerate().map(|(i, line)| Addition {
                path: path.to_owned(),
                line: i + 1,
                text: line.trim().to_owned(),
            }));
    }
    Ok(delta.written())
}

pub(super) fn lines() -> Result<Written> {
    let base = super::super::check_base()?
        .ok_or("check-quality: fetch the branch history or set STILRA_CHECK_BASE")?;
    let mut written = since(&base)?;
    // A CI push or synthetic pull-request merge is accountable for its entire range.
    if std::env::var_os("STILRA_CHECK_BASE").is_some_and(|value| !value.is_empty()) {
        return Ok(written);
    }

    let merges = git::output(&[
        "rev-list",
        "--merges",
        "--first-parent",
        "--parents",
        &format!("{base}..HEAD"),
    ])?;
    let mut tips: BTreeSet<_> = merges
        .lines()
        .flat_map(|row| row.split_whitespace().skip(2))
        .collect();
    let pending = git::output(&["rev-parse", "--verify", "-q", "MERGE_HEAD"]);
    if let Ok(tip) = &pending {
        tips.insert(tip);
    }

    for tip in tips {
        let local = since(tip)?;
        written.retain(|path, numbers| {
            numbers.retain(|line| local.get(path).is_some_and(|set| set.contains(line)));
            !numbers.is_empty()
        });
    }
    Ok(written)
}
