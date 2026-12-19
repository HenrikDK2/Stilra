//! The binary against a real git tree: every command, broken sources and changing files.

use std::path::PathBuf;
use std::process::Command;
use std::time::SystemTime;

type Outcome = Result<(), Box<dyn std::error::Error>>;

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> std::io::Result<Self> {
        let dir = std::env::temp_dir().join(format!("peek-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let status = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()?;
        assert!(status.success());
        Ok(Self(dir))
    }

    fn write(&self, path: &str, text: &str) -> std::io::Result<()> {
        let path = self.0.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, text)
    }

    fn git(&self, args: &[&str]) -> std::io::Result<()> {
        let status = Command::new("git")
            .args(args)
            .current_dir(&self.0)
            .status()?;
        assert!(status.success(), "git {args:?}");
        Ok(())
    }

    fn peek_in(&self, dir: &str, args: &[&str]) -> std::io::Result<(i32, String)> {
        let out = Command::new(env!("CARGO_BIN_EXE_peek"))
            .args(args)
            .current_dir(self.0.join(dir))
            .output()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        Ok((out.status.code().unwrap_or(-1), text))
    }

    fn peek(&self, args: &[&str]) -> std::io::Result<(i32, String)> {
        self.peek_in("", args)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("cannot remove {}: {error}", self.0.display());
        }
    }
}

const WORLD: &str = "//! World.\n\npub struct World;\n\nimpl World {\n    /// Advance one tick.\n    pub fn step_world(&mut self) {\n        helper();\n    }\n}\n\nfn helper() {}\n";

#[test]
fn every_command_answers() -> Outcome {
    let repo = Repo::new("commands")?;
    repo.write("src/world.rs", WORLD)?;
    repo.write("notes/a.md", "# Top\n\n## Goals\n\nShip.\n\n## Next\n")?;

    let (code, out) = repo.peek(&["outline", "src/world.rs"])?;
    assert_eq!(code, 0);
    assert!(
        out.starts_with("src/world.rs (12 lines)\n  3-3 pub struct World\n"),
        "{out}"
    );

    let (_, out) = repo.peek(&["outline", "src"])?;
    assert!(
        out.contains("6-9 pub fn step_world") && !out.contains("helper"),
        "{out}"
    );

    let (_, out) = repo.peek(&["symbol", "World::step_world"])?;
    assert_eq!(
        out,
        "src/world.rs:6-9 (in World)\n    /// Advance one tick.\n    pub fn step_world(&mut self) {\n        helper();\n    }\n"
    );

    let (_, out) = repo.peek(&["symbol", "World"])?;
    assert!(
        out.contains("pub struct World;\nimpl blocks: src/world.rs:5-10"),
        "{out}"
    );

    let (_, out) = repo.peek(&["uses", "helper"])?;
    assert_eq!(
        out,
        "def src/world.rs:12 fn helper() {}\nsrc/world.rs:8 helper();\n"
    );

    let (_, out) = repo.peek(&["find", "step", "tick"])?;
    assert!(
        out.starts_with("src/world.rs:6-9 pub fn step_world"),
        "{out}"
    );

    let (_, out) = repo.peek(&["section", "notes/a.md", "goals"])?;
    assert_eq!(out, "notes/a.md:3-6\n## Goals\n\nShip.\n\n");

    let (_, out) = repo.peek(&["outline", "notes/a.md"])?;
    assert!(out.contains("3-6 Goals"), "{out}");
    Ok(())
}

#[test]
fn misses_and_mistakes_have_distinct_exit_codes() -> Outcome {
    let repo = Repo::new("misses")?;
    repo.write("a.rs", "fn a() {}\n")?;
    repo.write("a.md", "# Only\n")?;
    assert_eq!(repo.peek(&["symbol", "nope"])?.0, 1);
    assert_eq!(repo.peek(&["uses", "nope"])?.0, 1);
    assert_eq!(repo.peek(&["find", "zzz"])?.0, 1);
    let (code, out) = repo.peek(&["section", "a.md", "nope"])?;
    assert!(code == 1 && out.contains("a.md:1-1 Only"), "{out}");
    assert_eq!(repo.peek(&["outline", "gone.rs"])?.0, 2);
    assert_eq!(repo.peek(&["symbol"])?.0, 2);
    Ok(())
}

#[test]
fn help_fits_fifteen_lines_with_an_example_per_command() -> Outcome {
    let repo = Repo::new("help")?;
    let (code, out) = repo.peek(&["--help"])?;
    assert_eq!(code, 0);
    assert!(out.lines().count() <= 15);
    for command in ["outline", "symbol", "uses", "find", "section"] {
        assert!(out.contains(&format!("peek {command} ")), "{command}");
    }
    Ok(())
}

#[test]
fn malformed_rust_is_still_readable() -> Outcome {
    let repo = Repo::new("malformed")?;
    repo.write("bad.rs", "fn ok() {}\nimpl {{{ fn broken( \"open\n")?;
    repo.write(
        "cut.rs",
        "pub mod half {\n    pub fn inside() {\n        let x = '\\\u{e9}",
    )?;
    repo.write("junk.rs", "}}}}\n/* never closed\nfn hidden() {}\n")?;
    std::fs::write(repo.0.join("bytes.rs"), b"fn latin() {} // \xff\xfe\n")?;
    for name in ["ok", "inside", "latin"] {
        let (code, out) = repo.peek(&["symbol", name])?;
        assert_eq!(code, 0, "{name}: {out}");
    }
    assert_eq!(repo.peek(&["symbol", "hidden"])?.0, 1);
    for file in ["bad.rs", "cut.rs", "junk.rs", "bytes.rs"] {
        assert_eq!(repo.peek(&["outline", file])?.0, 0, "{file}");
    }
    Ok(())
}

#[test]
fn answers_follow_every_change() -> Outcome {
    let repo = Repo::new("changes")?;
    repo.write("a.rs", "fn alpha() {}\n")?;
    repo.git(&["add", "a.rs"])?;
    assert_eq!(repo.peek(&["symbol", "alpha"])?.0, 0);

    // Same size and same modification time: what a stamp-keyed cache would miss.
    let stamp: SystemTime = std::fs::metadata(repo.0.join("a.rs"))?.modified()?;
    repo.write("a.rs", "fn omega() {}\n")?;
    std::fs::File::options()
        .write(true)
        .open(repo.0.join("a.rs"))?
        .set_modified(stamp)?;
    assert_eq!(repo.peek(&["symbol", "alpha"])?.0, 1);
    assert_eq!(repo.peek(&["symbol", "omega"])?.0, 0);

    repo.write("new/b.rs", "fn fresh() {}\n")?;
    assert!(
        repo.peek(&["symbol", "fresh"])?
            .1
            .starts_with("new/b.rs:1-1")
    );

    // Deleted but still tracked.
    std::fs::remove_file(repo.0.join("a.rs"))?;
    assert_eq!(repo.peek(&["symbol", "omega"])?.0, 1);

    std::fs::rename(repo.0.join("new/b.rs"), repo.0.join("new/c.rs"))?;
    assert!(
        repo.peek(&["symbol", "fresh"])?
            .1
            .starts_with("new/c.rs:1-1")
    );
    Ok(())
}

#[test]
fn paths_are_relative_to_where_it_runs_and_ignored_files_are_skipped() -> Outcome {
    let repo = Repo::new("subdir")?;
    repo.write("a/x.rs", "fn here() {}\n")?;
    repo.write("b/y.rs", "fn there() {}\n")?;
    repo.write("target/z.rs", "fn ignored() {}\n")?;
    repo.write(".gitignore", "target/\n")?;
    assert!(
        repo.peek_in("a", &["symbol", "here"])?
            .1
            .starts_with("x.rs:1-1")
    );
    assert!(
        repo.peek_in("a", &["symbol", "there"])?
            .1
            .starts_with("../b/y.rs:1-1")
    );
    assert_eq!(repo.peek(&["symbol", "ignored"])?.0, 1);
    Ok(())
}

#[test]
fn long_answers_are_cut_and_say_so() -> Outcome {
    let repo = Repo::new("caps")?;
    let body = "    let x = 1;\n".repeat(300);
    repo.write("big.rs", &format!("fn big() {{\n{body}}}\n"))?;
    let calls = "fn c() { big() }\n".repeat(100);
    repo.write("calls.rs", &calls)?;
    repo.write("doc.md", &format!("# Long\n{}", "text\n".repeat(300)))?;

    let (_, out) = repo.peek(&["symbol", "big"])?;
    assert!(
        out.ends_with("cut: 182 lines; rest is big.rs:121-302\n"),
        "{out}"
    );
    let (_, out) = repo.peek(&["uses", "big"])?;
    assert!(
        out.ends_with("cut: 94 of 101 lines: calls.rs(94)\n"),
        "{out}"
    );
    let (_, out) = repo.peek(&["section", "doc.md", "long"])?;
    assert!(
        out.ends_with("cut: 151 lines; rest is doc.md:151-301\n"),
        "{out}"
    );
    Ok(())
}
