//! Local repositories and child-command fixtures; no real Nix or desktop runs.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

pub struct Fixture {
    pub root: PathBuf,
    pub repo: PathBuf,
    pub origin: PathBuf,
    pub local_revision: String,
    pub remote_revision: String,
    pub advanced_revision: String,
}

impl Fixture {
    pub fn new() -> Self {
        let sequence = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "stilra stress ref-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let mut fixture = Self {
            repo: root.join("caller repo"),
            origin: root.join("origin.git"),
            root,
            local_revision: String::new(),
            remote_revision: String::new(),
            advanced_revision: String::new(),
        };
        fs::create_dir(&fixture.repo).unwrap();
        fs::create_dir(&fixture.origin).unwrap();
        fixture.git(&["init", "-q", "-b", "caller"]);
        git_at(&fixture.origin, &["init", "-q", "--bare"]);
        fixture.write(".gitignore", ".target/\n");
        fixture.write(".justfile", "bench-stress *args:\n    @echo fixture\n");
        fixture.write("flake.nix", "{}\n");
        fixture.write("Cargo.toml", "[workspace]\n");
        fixture.write("README.md", "caller base\n");
        fixture.write("source.txt", "caller source\n");
        fixture.write("tools/fixture.txt", "nested invocation directory\n");
        fixture.git(&["add", "-A"]);
        fixture.git(&["commit", "-q", "-m", "caller"]);
        fixture.git(&["remote", "add", "origin", path_text(&fixture.origin)]);
        fixture.git(&["checkout", "-q", "--detach"]);
        fixture.write("source.txt", "remote source\n");
        fixture.git(&["commit", "-qam", "selected remote revision"]);
        fixture.write("source.txt", "advanced remote source\n");
        fixture.git(&["commit", "-qam", "later remote revision"]);

        // Publish both tips together. Only the simulated workload advances topic/stress.
        fixture.git(&[
            "push",
            "-q",
            "origin",
            "HEAD~1:refs/heads/topic/stress",
            "HEAD:refs/heads/future",
        ]);
        let revisions = fixture.git(&["rev-list", "--reverse", "HEAD"]);
        let [local, remote, advanced] = revisions.lines().collect::<Vec<_>>()[..] else {
            panic!("expected three fixture revisions")
        };
        fixture.local_revision = local.to_owned();
        fixture.remote_revision = remote.to_owned();
        fixture.advanced_revision = advanced.to_owned();
        fixture.git(&["checkout", "-q", "caller"]);
        fixture.git(&["branch", "topic/stress", &fixture.local_revision]);
        fixture.git(&[
            "update-ref",
            "refs/remotes/origin/topic/stress",
            &fixture.local_revision,
        ]);
        fixture.git(&["tag", "local-tag", &fixture.remote_revision]);
        fixture.link_tool("nix", "fake-nix.sh");
        fixture.link_tool("just", "fake-just.sh");
        write(
            &fixture.root.join("outside-secret.txt"),
            "outside content\n",
        );
        write(
            &fixture.root.join("external target/keep"),
            "external build\n",
        );

        fixture
    }

    pub fn git(&self, args: &[&str]) -> String {
        git_at(&self.repo, args)
    }

    pub fn write(&self, name: &str, body: &str) {
        write(&self.repo.join(name), body);
    }

    /// Avoid executable writers that concurrent child processes could inherit.
    pub fn link_tool(&self, name: &str, fixture: &str) {
        let directory = self.root.join("bin");
        fs::create_dir_all(&directory).unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/stress_ref")
            .join(fixture);
        symlink(source, directory.join(name)).unwrap();
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let inherited_path = std::env::var_os("PATH").unwrap_or_default();
        let search =
            std::iter::once(self.root.join("bin")).chain(std::env::split_paths(&inherited_path));
        let mut command = Command::new("bash");
        command
            .args([
                "-c",
                "umask 022; \"$@\"; result=$?; umask > \"$STRESS_REF_FIXTURE/caller-umask\"; exit \"$result\"",
                "stress-ref-fixture",
                env!("CARGO_BIN_EXE_stilra-bench"),
            ])
            .arg("bench-stress-ref")
            .args(args)
            .current_dir(self.repo.join("tools"))
            .env("PATH", std::env::join_paths(search).unwrap())
            .env("STILRA_STRESS_CACHE", "0")
            .env("STRESS_REF_FIXTURE", &self.root)
            .env("STRESS_REF_ORIGIN", &self.origin)
            .env("STRESS_REF_ADVANCE_TO", &self.advanced_revision)
            .env("STRESS_REF_MOVE_ORIGIN", "")
            .env("STRESS_REF_FAIL_RUN", "")
            .env("STRESS_REF_FAIL_BUILD", "")
            .env("STRESS_REF_MUTATE", "")
            .env("STRESS_REF_CARGO_CASE", "")
            .env("CARGO_TARGET_DIR", self.root.join("external target"))
            .env("STILRA_BENCH_PROFILE", "bench-fast")
            .env("STILRA_DEV_ENV", "caller-only");
        isolate_git(&mut command);

        command
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    pub fn snapshot(&self) -> Vec<String> {
        [
            vec!["status", "--porcelain=v1", "--untracked-files=all"],
            vec!["diff", "--binary"],
            vec!["diff", "--cached", "--binary"],
            vec!["ls-files", "--stage"],
            vec!["symbolic-ref", "HEAD"],
            vec!["for-each-ref", "--format=%(refname) %(objectname)"],
            vec!["worktree", "list", "--porcelain"],
        ]
        .iter()
        .map(|args| self.git(args))
        .collect()
    }

    pub fn artifact(&self) -> PathBuf {
        let found: Vec<_> = fs::read_dir(self.repo.join(".target/stress"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.join("manifest.json").is_file())
            .collect();
        assert_eq!(found.len(), 1, "evidence directories: {found:?}");

        found[0].clone()
    }

    pub fn call_count(&self) -> usize {
        fs::read_to_string(self.root.join("calls/count"))
            .map_or(0, |text| text.trim().parse().unwrap())
    }

    pub fn call_text(&self, index: usize, name: &str) -> String {
        fs::read_to_string(self.root.join(format!("calls/{index:03}/{name}"))).unwrap()
    }

    pub fn call_args(&self, index: usize) -> Vec<String> {
        self.call_text(index, "argv")
            .split_terminator('\0')
            .map(str::to_owned)
            .collect()
    }

    pub fn assert_cleaned_worktrees(&self) {
        for index in 1..=self.call_count() {
            let cwd = self.call_text(index, "cwd");
            assert!(!Path::new(cwd.trim()).exists(), "retained worktree {cwd}");
        }
        assert_eq!(
            self.git(&["for-each-ref", "--format=%(refname)", "refs/stilra"]),
            ""
        );
        assert_eq!(
            fs::read_to_string(self.root.join("caller-umask")).unwrap(),
            "0022\n"
        );
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn write(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

pub fn path_text(path: &Path) -> &str {
    path.to_str().unwrap()
}

pub fn git_at(dir: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    command
        .args([
            "-c",
            "user.name=Stress Fixture",
            "-c",
            "user.email=stress@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir);
    isolate_git(&mut command);
    let output = command.output().unwrap();
    assert_success(&output);

    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn isolate_git(command: &mut Command) {
    command
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env("GIT_TERMINAL_PROMPT", "0");
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
    ] {
        command.env_remove(key);
    }
}

pub fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "status: {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
