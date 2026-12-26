//! A patch without its ceremony: file counts, changed lines and adjacent context.

const PER_FILE: usize = 60;
const TOTAL: usize = 200;

#[derive(Default)]
struct File {
    path: String,
    added: usize,
    removed: usize,
    body: Vec<String>,
    cut: usize,
    in_hunk: bool,
    previous_changed: bool,
    context: Option<String>,
}

fn is_lockfile(path: &str) -> bool {
    let name = path
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_end_matches('"');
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

impl File {
    fn show(&mut self, line: String) {
        if self.body.len() == PER_FILE || is_lockfile(&self.path) {
            self.cut += 1;
        } else {
            self.body.push(line);
        }
    }

    fn take(&mut self, line: &str) {
        let changed = self.in_hunk && line.starts_with(['+', '-']);
        if changed {
            if let Some(context) = self.context.take() {
                self.show(context);
            }

            self.added += usize::from(line.starts_with('+'));
            self.removed += usize::from(line.starts_with('-'));
            self.show(crate::wrap::short(line));
        } else if line.starts_with("@@") {
            self.in_hunk = true;
            self.context = None;
            self.show(crate::wrap::short(&hunk(line)));
        } else if self.in_hunk && line.starts_with(' ') {
            let context = crate::wrap::short(line);
            if self.previous_changed {
                self.show(context);
            } else {
                self.context = Some(context);
            }
        } else if self.in_hunk
            || ["new file", "deleted file", "rename ", "Binary files"]
                .iter()
                .any(|prefix| line.starts_with(prefix))
        {
            self.context = None;
            self.show(crate::wrap::short(line));
        }

        self.previous_changed = changed;
    }
}

#[derive(Default)]
pub struct Patch {
    current: Option<File>,
    files: usize,
    added: usize,
    removed: usize,
    output: Vec<String>,
    cut: usize,
}

impl Patch {
    pub fn line(&mut self, line: &str) {
        let header = ["diff --git ", "diff --cc ", "diff --combined "]
            .iter()
            .find_map(|prefix| line.strip_prefix(prefix));
        if let Some(header) = header {
            self.close();
            let path = header.rsplit_once(" b/").map_or(header, |(_, path)| path);
            self.current = Some(File {
                path: path.to_owned(),
                ..File::default()
            });
        } else if let Some(file) = &mut self.current {
            file.take(line);
        }
    }

    fn close(&mut self) {
        let Some(mut file) = self.current.take() else {
            return;
        };

        self.files += 1;
        self.added += file.added;
        self.removed += file.removed;
        let room = TOTAL.saturating_sub(self.output.len() + 1);
        let shown = file.body.len().min(room.saturating_sub(1));
        let omitted = file.cut + file.body.len() - shown;
        self.cut += omitted;
        if room == 0 {
            self.cut += 1;
            return;
        }

        let path = crate::wrap::short(&file.path);
        let mut header = format!("== {path} (+{} -{})", file.added, file.removed);
        if omitted != 0 {
            use std::fmt::Write as _;
            let _ = write!(header, ", {omitted} lines cut");
        }

        self.output.push(header);
        file.body.truncate(shown);
        self.output.extend(file.body);
    }

    pub fn finish(mut self) -> Option<(Vec<String>, usize)> {
        self.close();
        if self.files == 0 {
            return None;
        }

        self.output.insert(
            0,
            format!("{} files, +{} -{}", self.files, self.added, self.removed),
        );
        Some((self.output, self.cut))
    }
}

#[cfg(test)]
fn compact(log: &str) -> Option<(Vec<String>, usize)> {
    let mut patch = Patch::default();
    log.lines().for_each(|line| patch.line(line));
    patch.finish()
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

    #[test]
    fn file_and_hunk_headers_share_the_total_budget() {
        let name = "α".repeat(1_000);
        let patch =
            format!("diff --git a/{name} b/{name}\n@@ -1 +1 @@ {name}\n+line\n").repeat(800);
        let (shown, omitted) = compact(&patch).unwrap();
        assert_eq!(shown.len(), TOTAL);
        assert_eq!(shown[0], "800 files, +800 -0");
        assert!(shown[1].len() < 400 && shown[2].len() < 400);
        assert_eq!(omitted, 800 * 3 - (TOTAL - 1));
    }
}
