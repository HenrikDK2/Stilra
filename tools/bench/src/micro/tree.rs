//! Source trees to build: the working tree, or a detached worktree per git ref.
//!
//! A ref's worktree lives at `.target/b/w-SLUG` and builds into `.target/b/t-SLUG`; both stay
//! between runs, so the next run only recompiles what changed. Before every run the worktree is
//! reset to the ref, then [`Tree::overlay`] copies the head's harness and the crate's
//! `benches/` into it: both sides time the same benchmark code, only the code under test differs.

use crate::common::{Result, git, repo};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The harness every bench target links.
pub(super) const HARNESS: &str = "libs/platform/microbench";
const HARNESS_DEPENDENCY: &str = "stilra-microbench";
/// The sys module the harness needs; trees older than it get it copied in.
pub(super) const HOST_MODULE: &str = "libs/platform/sys/src/bench_host.rs";
const SYS_LIB: &str = "libs/platform/sys/src/lib.rs";

pub struct Tree {
    /// Repository checkout cargo runs in.
    pub root: PathBuf,
    /// `CARGO_TARGET_DIR`; `None` keeps the checkout's configured target directory.
    pub target: Option<PathBuf>,
    /// Short commit, or `worktree` for uncommitted sources.
    pub revision: String,
}

pub(super) fn checkout_key(role: &str, reference: &str) -> String {
    format!(
        "{role}.{}",
        crate::common::sha256::sha256(reference.as_bytes())
    )
}

#[cfg(test)]
mod lanes;

impl Tree {
    pub fn working() -> Tree {
        Tree {
            root: repo::root().to_path_buf(),
            target: None,
            revision: "worktree".into(),
        }
    }

    pub fn label(&self) -> String {
        self.revision.clone()
    }

    /// The detached worktree of `reference`, created or reset to it.
    pub fn checkout(role: &str, reference: &str) -> Result<Tree> {
        Self::lane(".target/b", &checkout_key(role, reference), reference)
    }

    /// A persistent worktree `BASE/w-NAME` (target `BASE/t-NAME`) reset to `reference`; the
    /// target directory stays warm between runs.
    pub fn lane(base: &str, name: &str, reference: &str) -> Result<Tree> {
        let commit = git::output(&["rev-parse", "--verify", &format!("{reference}^{{commit}}")])
            .map_err(|_| format!("unknown git ref {reference}"))?;
        let slug: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let base = repo::root().join(base);
        let root = base.join(format!("w-{slug}"));

        let target = base.join(format!("t-{slug}"));
        for path in [&base, &root, &target] {
            match fs::symlink_metadata(path) {
                Ok(meta) if !meta.is_dir() => {
                    return Err(format!(
                        "benchmark lane path is not a plain directory: {}",
                        path.display()
                    ));
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("{}: {error}", path.display())),
            }
        }

        if root.join(".git").exists() {
            run(
                &root,
                &["checkout", "--quiet", "--force", "--detach", &commit],
            )?;
            run(&root, &["clean", "--quiet", "-fd"])?;
        } else {
            fs::create_dir_all(&base).map_err(|error| error.to_string())?;
            let path = root.display().to_string();
            run(
                repo::root(),
                &["worktree", "add", "--quiet", "--detach", &path, &commit],
            )?;
        }

        Ok(Tree {
            root,
            target: Some(target),
            revision: commit.chars().take(10).collect(),
        })
    }

    /// Copy `from`'s harness and the crate's `benches/` into this tree, and declare the bench
    /// targets and the harness dependency if this tree's manifest predates them.
    pub fn overlay(&self, from: &Tree, crate_dir: &Path) -> Result<()> {
        let canonical = |path: &Path| path.canonicalize().map_err(|error| error.to_string());
        if canonical(&self.root)? == canonical(&from.root)? {
            return Err("benchmark worktrees overlap".into());
        }
        copy_dir(&from.root.join(HARNESS), &self.root.join(HARNESS))?;
        self.overlay_host_module(from)?;
        let benches = crate_dir.join("benches");
        let target = self.root.join(&benches);
        let _ = fs::remove_dir_all(&target);
        copy_dir(&from.root.join(&benches), &target)?;

        let manifest = self.root.join(crate_dir).join("Cargo.toml");
        let ours = fs::read_to_string(&manifest).map_err(|error| error.to_string())?;
        let theirs = fs::read_to_string(from.root.join(crate_dir).join("Cargo.toml"))
            .map_err(|error| error.to_string())?;
        let depth = crate_dir.components().count();
        let patched = patch_manifest(&ours, &theirs, &format!("{}{HARNESS}", "../".repeat(depth)));

        if patched != ours {
            fs::write(&manifest, patched).map_err(|error| error.to_string())?;
        }

        Ok(())
    }
}

impl Tree {
    /// The harness links `stilra_sys::bench_host`; give an older tree's sys crate that module.
    fn overlay_host_module(&self, from: &Tree) -> Result<()> {
        let source = from.root.join(HOST_MODULE);
        let sys = self.root.join(SYS_LIB);
        let lib =
            fs::read_to_string(&sys).map_err(|error| format!("{}: {error}", sys.display()))?;

        if let Some(patched) = with_host_module(&lib) {
            fs::copy(&source, self.root.join(HOST_MODULE))
                .map_err(|error| format!("{}: {error}", source.display()))?;
            fs::write(&sys, patched).map_err(|error| error.to_string())?;
        }

        Ok(())
    }
}

/// `lib` with `pub mod bench_host;` declared, or `None` when it already is.
fn with_host_module(lib: &str) -> Option<String> {
    if lib.contains("mod bench_host;") {
        return None;
    }

    let at = lib.find("pub mod anon_map;")?;

    Some(format!("{}pub mod bench_host;\n{}", &lib[..at], &lib[at..]))
}

/// `ours` plus the `[[bench]]` blocks of `theirs` it lacks and, when missing, the harness as a
/// path dev-dependency.
fn patch_manifest(ours: &str, theirs: &str, harness_path: &str) -> String {
    let mut text = ours.to_owned();

    if !text.contains(HARNESS_DEPENDENCY) {
        let line = format!("{HARNESS_DEPENDENCY} = {{ path = \"{harness_path}\" }}\n");
        text = match text.find("[dev-dependencies]\n") {
            Some(at) => {
                let end = at + "[dev-dependencies]\n".len();
                format!("{}{line}{}", &text[..end], &text[end..])
            }
            None => format!("{}\n\n[dev-dependencies]\n{line}", text.trim_end()),
        };
    }

    for block in theirs.split("\n[[bench]]\n").skip(1) {
        let block = block.split("\n[").next().unwrap_or(block).trim_end();
        let name = block.lines().find(|line| line.starts_with("name"));

        if name.is_some_and(|name| !text.contains(name)) {
            text = format!("{}\n\n[[bench]]\n{block}\n", text.trim_end());
        }
    }

    text
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to).map_err(|error| format!("{}: {error}", to.display()))?;
    let entries = fs::read_dir(from).map_err(|error| format!("{}: {error}", from.display()))?;

    for entry in entries.flatten() {
        let path = entry.path();
        let destination = to.join(entry.file_name());

        if path.is_dir() {
            copy_dir(&path, &destination)?;
        } else {
            fs::copy(&path, &destination)
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
    }

    Ok(())
}

fn run(directory: &Path, args: &[&str]) -> Result<()> {
    let status = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(args)
        .status()
        .map_err(|error| format!("git: {error}"))?;

    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("git {args:?} failed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "[package]\nname = \"x\"\n\n[dev-dependencies]\nstilra-microbench.workspace = true\n\n[[bench]]\nname = \"pixels\"\nharness = false\n";

    #[test]
    fn old_sys_libs_gain_the_host_module_once() {
        let patched = with_host_module("pub mod ancillary;\npub mod anon_map;\n").unwrap();
        assert_eq!(
            patched,
            "pub mod ancillary;\npub mod bench_host;\npub mod anon_map;\n"
        );
        assert_eq!(with_host_module(&patched), None);
    }

    #[test]
    fn old_manifests_gain_the_harness_and_bench_targets() {
        let patched = patch_manifest(
            "[package]\nname = \"x\"\n",
            HEAD,
            "../../libs/platform/microbench",
        );
        assert!(patched.contains("[dev-dependencies]\nstilra-microbench = { path = \"../../libs/platform/microbench\" }\n"));
        assert!(patched.ends_with("[[bench]]\nname = \"pixels\"\nharness = false\n"));

        let with_dev = "[package]\nname = \"x\"\n\n[dev-dependencies]\nfoo = \"1\"\n";
        let patched = patch_manifest(with_dev, HEAD, "../m");
        assert!(
            patched.contains("[dev-dependencies]\nstilra-microbench = { path = \"../m\" }\nfoo")
        );
    }

    #[test]
    fn current_manifests_stay_unchanged() {
        assert_eq!(patch_manifest(HEAD, HEAD, "../m"), HEAD);
    }
}
