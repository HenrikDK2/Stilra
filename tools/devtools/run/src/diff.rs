//! A patch without its ceremony: per file counts, hunk places, changed lines and one line of
//! context on each side.

const PER_FILE: usize = 60;
const TOTAL: usize = 200;
const WIDTH: usize = 160;

#[derive(Default)]
struct File {
    path: String,
    added: usize,
    removed: usize,
    /// Hunk headers and body lines.
    lines: Vec<String>,
}

fn is_lockfile(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    ["Cargo.lock", "flake.lock", "package-lock.json"].contains(&name)
}

/// `@@ -1,2 +30,4 @@ fn name` as `@30 fn name`.
fn hunk(line: &str) -> String {
    let Some((ranges, context)) = line.trim_start_matches('@').split_once("@@") else {
        return line.to_string();
    };
    let start = ranges
        .split_whitespace()
        .find_map(|r| r.strip_prefix('+'))
        .and_then(|r| r.split(',').next())
        .unwrap_or("?");
    format!("@{start} {}", context.trim())
        .trim_end()
        .to_string()
}

fn short(line: &str) -> String {
    match line.char_indices().nth(WIDTH) {
        None => line.to_string(),
        Some((at, _)) => format!("{}…", &line[..at]),
    }
}

impl File {
    fn take(&mut self, line: &str, in_hunk: bool) {
        if line.starts_with("@@") {
            self.lines.push(hunk(line));
        } else if in_hunk {
            self.added += usize::from(line.starts_with('+'));
            self.removed += usize::from(line.starts_with('-'));
            self.lines.push(short(line));
        } else if ["new file", "deleted file", "rename ", "Binary files"]
            .iter()
            .any(|p| line.starts_with(p))
        {
            self.lines.push(line.to_string());
        }
    }

    /// Body lines, keeping only context next to a change.
    fn body(&self) -> Vec<&str> {
        let changed = |at: usize| {
            self.lines
                .get(at)
                .is_some_and(|l| l.starts_with(['+', '-']))
        };
        (0..self.lines.len())
            .filter(|&at| {
                !self.lines[at].starts_with(' ') || changed(at + 1) || changed(at.wrapping_sub(1))
            })
            .map(|at| self.lines[at].as_str())
            .collect()
    }
}

fn files(log: &str) -> Vec<File> {
    let mut all: Vec<File> = Vec::new();
    let mut in_hunk = false;
    for line in log.lines() {
        // `--cc` and `--combined` head the unmerged files of a conflict.
        let header = ["diff --git ", "diff --cc ", "diff --combined "]
            .iter()
            .find_map(|p| line.strip_prefix(p));
        if let Some(header) = header {
            let path = header.rsplit_once(" b/").map_or(header, |(_, b)| b);
            all.push(File {
                path: path.to_string(),
                ..File::default()
            });
            in_hunk = false;
        } else if let Some(file) = all.last_mut() {
            in_hunk |= line.starts_with("@@");
            file.take(line, in_hunk);
        }
    }
    all
}

/// The compacted patch and how many lines were left out; `None` if `log` is not a patch.
pub fn compact(log: &str) -> Option<(Vec<String>, usize)> {
    let files = files(log);
    if files.is_empty() {
        return None;
    }
    let added: usize = files.iter().map(|f| f.added).sum();
    let removed: usize = files.iter().map(|f| f.removed).sum();
    let mut out = vec![format!("{} files, +{added} -{removed}", files.len())];
    let mut cut = 0;
    for file in &files {
        let counts = format!("== {} (+{} -{})", file.path, file.added, file.removed);
        let body = file.body();
        let room = if is_lockfile(&file.path) {
            0
        } else {
            TOTAL.saturating_sub(out.len()).min(PER_FILE)
        };
        let shown = body.len().min(room);
        cut += body.len() - shown;
        if shown < body.len() {
            out.push(format!("{counts}, {} lines cut", body.len() - shown));
        } else {
            out.push(counts);
        }
        out.extend(body[..shown].iter().map(|l| (*l).to_string()));
    }
    Some((out, cut))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "diff --git a/src/a.rs b/src/a.rs
index 111..222 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,7 +1,7 @@ fn a()
 one
 two
 three
-four
+4
 five
 six
--- a removed comment
diff --git a/Cargo.lock b/Cargo.lock
index 1..2 100644
--- a/Cargo.lock
+++ b/Cargo.lock
@@ -1 +1 @@
-x
+y
";

    #[test]
    fn keeps_changes_drops_headers_and_collapses_lockfiles() {
        let (out, cut) = compact(PATCH).unwrap();
        assert_eq!(
            out,
            [
                "2 files, +2 -3",
                "== src/a.rs (+1 -2)",
                "@1 fn a()",
                " three",
                "-four",
                "+4",
                " five",
                " six",
                "--- a removed comment",
                "== Cargo.lock (+1 -1), 3 lines cut",
            ]
        );
        assert_eq!(cut, 3);
    }

    #[test]
    fn long_files_are_capped_and_stat_output_is_not_a_patch() {
        let body = "+n\n".repeat(100);
        let (out, cut) = compact(&format!("diff --git a/x b/x\n@@ -0 +1,100 @@\n{body}")).unwrap();
        assert_eq!((out.len(), cut), (2 + PER_FILE, 101 - PER_FILE));
        assert!(compact(" a.rs | 2 +-\n").is_none());
    }
}
