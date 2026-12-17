//! ctx over a throwaway git repository: spans and kinds, fresh index, queries, co-change.

use super::ctx_walk::rust_items;
use super::{ctx_cmds, ctx_history, ctx_impact, ctx_index};
use std::path::Path;
use std::process::Command;
use stilra_tool_common::testing::TempDir;

const CLOCK: &str = r##"//! Virtual clock.
use std::time::Duration;

const LIMIT: u32 = 4;
static TABLE: [u8; 2] = [1, 2];

/// Virtual now, as the compositor reads it.
pub fn virtual_now() -> u64 {
    let s = r#"{ not a brace "#;
    let c = '{';
    0
}

pub struct Clock<'a> {
    name: &'a str,
}

impl<'a> std::fmt::Debug for Clock<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        Ok(())
    }
}

impl Clock<'_> {
    pub const fn rearm_timer(&self, dt: Duration) -> bool {
        virtual_now() > 0
    }
}

extern "C" {
    fn clock_gettime(clock: i32) -> i32;
}

#[cfg(test)]
mod tests {
    #[test]
    fn rearm_works() {
        super::virtual_now();
    }
}
"##;
const USER: &str = "pub fn tick() -> u64 {\n    clock::virtual_now()\n}\n";

fn write(root: &Path, path: &str, text: &str) {
    let target = root.join(path);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(target, text).unwrap();
}

fn git(root: &Path, args: &[&str]) {
    let done = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
}

fn repo(name: &str) -> TempDir {
    let dir = TempDir::new(&format!("stilra-dev-ctx-{name}"));
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.email", "t@example.invalid"]);
    git(root, &["config", "user.name", "t"]);
    write(root, ".gitignore", "/.target/\n");
    write(
        root,
        "libs/clock/Cargo.toml",
        "[package]\nname = \"clock\"\nversion.workspace = true\n",
    );
    write(root, "libs/clock/src/lib.rs", CLOCK);
    write(
        root,
        "apps/user/Cargo.toml",
        "[package]\nname = \"user\"\n[dependencies]\nclock = { path = \"../../libs/clock\" }\n",
    );
    write(root, "apps/user/src/main.rs", USER);
    write(
        root,
        "tools/scripts/tool.py",
        "\"\"\"Tool.\"\"\"\n\n\ndef parse_window_state(text):\
            \n    \"\"\"Parse a window state.\"\"\"\n    return text\n",
    );
    write(
        root,
        "notes/guide.md",
        "# Guide\n\n## Window state\nHow window state persists.\n",
    );
    git(root, &["add", "-A"]);
    git(root, &["commit", "-qm", "clock: virtual clock and user"]);

    dir
}

#[test]
fn items_spans_and_kinds() {
    let items = rust_items(CLOCK);
    let find = |parent: &str, name: &str| {
        items
            .iter()
            .find(|i| i.parent == parent && i.name == name)
            .unwrap()
            .clone()
    };

    let now = find("", "virtual_now");

    assert_eq!(find("", "LIMIT").kind, "const");
    assert_eq!(find("", "TABLE").sig, "static TABLE: [u8; 2]");
    assert_eq!((now.start, now.line, now.end), (7, 8, 12));
    assert_eq!(now.doc, "Virtual now, as the compositor reads it.");
    assert_eq!(
        find("Clock", "rearm_timer").sig,
        "pub const fn rearm_timer(&self, dt: Duration) -> bool"
    );
    assert!(items.iter().any(|i| i.parent == "Clock" && i.name == "fmt"));
    assert!(
        items
            .iter()
            .any(|i| i.parent.is_empty() && i.name == "clock_gettime")
    );
    assert!(find("tests", "rearm_works").test && !now.test);
}

#[test]
fn queries_see_edits_and_new_files_at_once() {
    let dir = repo("queries");
    let root = dir.path();
    let (view, parsed) = ctx_index::ensure(root).unwrap();
    assert!(parsed >= 5 && view.find_symbol("brand_new_symbol").is_empty());
    let history = ctx_history::ensure(root).unwrap();

    let text = ctx_cmds::find(&view, "rearm timer", Some(&history), 10);
    assert!(
        text.starts_with("libs/clock/src/lib.rs 40L clock"),
        "{text}"
    );

    let (shown, code) = ctx_cmds::show(&view, "Clock::rearm_timer");
    assert_eq!(code, 0);
    assert!(shown.contains("libs/clock/src/lib.rs:25-27") && shown.contains("uses:"));
    assert!(shown.contains("virtual_now"));

    let (outline, _) = ctx_cmds::outline(&view, "clock", 6144);
    assert!(outline.contains("pub fn virtual_now() -> u64") && !outline.contains("rearm_works"));

    let (impact, _) = ctx_impact::impact(&view, "virtual_now", Some(&history));
    assert!(impact.contains("apps/user/src/main.rs:2 tick"), "{impact}");
    assert!(impact.contains("tests (1 items in 1 files)"));
    assert!(impact.contains("test-crates -p clock -p user"));

    write(
        root,
        "libs/clock/src/lib.rs",
        &format!("{CLOCK}\npub fn brand_new_symbol() {{}}\n"),
    );
    write(
        root,
        "apps/user/src/extra.rs",
        "pub fn untracked_helper() {}\n",
    );
    let (fresh, _) = ctx_index::ensure(root).unwrap();
    assert_eq!(fresh.find_symbol("brand_new_symbol").len(), 1);
    assert_eq!(fresh.find_symbol("untracked_helper").len(), 1);
    std::fs::remove_file(root.join("apps/user/src/extra.rs")).unwrap();
    assert!(
        ctx_index::ensure(root)
            .unwrap()
            .0
            .find_symbol("untracked_helper")
            .is_empty()
    );
}

#[test]
fn snapshot_answers_the_next_call_and_sees_changes() {
    let dir = repo("snapshot");
    let root = dir.path();
    let (first, _) = ctx_index::ensure(root).unwrap();
    let (second, parsed) = ctx_index::ensure(root).unwrap();

    assert_eq!(parsed, 0, "the second call reads the snapshot");
    assert_eq!(first.paths, second.paths);
    assert_eq!(
        first.find_symbol("virtual_now"),
        second.find_symbol("virtual_now")
    );
    assert_eq!(
        first.postings("clock").to_vec(),
        second.postings("clock").to_vec()
    );
    let at = second.find_symbol("virtual_now")[0];
    assert_eq!(first.items(at.0), second.items(at.0));

    write(
        root,
        "libs/clock/src/new_file.rs",
        "pub fn snapshot_probe() {}\n",
    );
    let (third, parsed) = ctx_index::ensure(root).unwrap();
    assert!(parsed >= 1 && third.find_symbol("snapshot_probe").len() == 1);
}

#[test]
fn history_extends_incrementally() {
    let dir = repo("history");
    let root = dir.path();
    ctx_history::ensure(root).unwrap();
    write(
        root,
        "apps/user/src/main.rs",
        &format!("{USER}\npub fn rearm_timer_twice() {{}}\n"),
    );
    write(
        root,
        "libs/clock/src/lib.rs",
        &format!("{CLOCK}\n// timer twice\n"),
    );
    git(root, &["commit", "-qam", "user: rearm timer twice"]);
    let history = ctx_history::ensure(root).unwrap();
    let partners = history.neighbours("apps/user/src/main.rs", 40);

    assert!(
        partners
            .iter()
            .any(|(p, c)| p == "libs/clock/src/lib.rs" && *c > 0.9),
        "{partners:?}"
    );
}
