//! Isolated Cargo graph checks: each component's filtered source must keep Cargo's view.

use super::fixtures::{clone_tree, source_entries};
use super::timing::phase;
use super::{Env, run};
use crate::common::Result;
use crate::common::json::Json;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn io<T>(result: std::io::Result<T>, what: &str) -> Result<T> {
    result.map_err(|error| format!("{what}: {error}"))
}

pub fn materialize(source: &Path, target: &Path) -> Result<()> {
    io(
        source_entries(source).and_then(|entries| clone_tree(&entries, target, true)),
        "materialize",
    )
}

fn text<'a>(json: &'a Json, key: &str) -> &'a str {
    json.get(key).as_str().unwrap_or("")
}

/// Package name to its Cargo targets, with the directory replaced by a stable token.
fn targets(cargo: &str, directory: &Path, env: &Env) -> Result<BTreeMap<String, String>> {
    let args = [
        cargo,
        "metadata",
        "--no-deps",
        "--format-version",
        "1",
        "--locked",
        "--offline",
    ];
    let data = Json::parse(&run(&args, Some(directory), Some(env))?)?;
    let shown = directory.display().to_string();

    Ok(data
        .get("packages")
        .items()
        .iter()
        .map(|package| {
            (
                text(package, "name").to_string(),
                package.get("targets").write().replace(&shown, "SOURCE"),
            )
        })
        .collect())
}

fn same_files(original: &Path, target: &Path, relative: &Path) -> Result<()> {
    let path = original.join(relative);
    let output = target.join(relative);
    let error = |e| format!("{}: {e}", path.display());
    let kind = fs::symlink_metadata(&path).map_err(error)?.file_type();
    let filtered = fs::symlink_metadata(&output)
        .map_err(|e| format!("{}: {e}", output.display()))?
        .file_type();
    if kind != filtered {
        return Err(format!(
            "{}: filtered source has a different file type",
            relative.display()
        ));
    }

    let identical = if kind.is_dir() {
        for entry in fs::read_dir(&path).map_err(error)? {
            let entry = entry.map_err(error)?;
            same_files(original, target, &relative.join(entry.file_name()))?;
        }
        true
    } else if kind.is_symlink() {
        io(fs::read_link(&path), &path.display().to_string())?
            == io(fs::read_link(&output), &output.display().to_string())?
    } else {
        io(fs::read(&path), &path.display().to_string())?
            == io(fs::read(&output), &output.display().to_string())?
    };

    if !identical {
        return Err(format!("{}: source bytes differ", relative.display()));
    }
    Ok(())
}

fn tree_command<'a>(cargo: &'a str, flags: &[&'a str]) -> Vec<&'a str> {
    let mut command = vec![
        cargo,
        "tree",
        "--locked",
        "--offline",
        "--target",
        "x86_64-unknown-linux-gnu",
        "--edges",
        "normal,build",
        "--prefix",
        "none",
        "--format",
        "{p} features={f}",
    ];
    command.extend(flags);

    command
}

fn check_poison(snapshot: &Json, target: &Path) -> Result<()> {
    let output = Command::new(text(snapshot, "rustc"))
        .arg("--crate-type=lib")
        .arg(target.join("libs/facade/app/src/lib.rs"))
        .current_dir(target)
        .output()
        .map_err(|error| format!("rustc: {error}"))?;
    let stderr = String::from_utf8_lossy(&output.stderr);

    if output.status.success() || !stderr.contains("Nix component source omitted a compiled target")
    {
        return Err("poisoned target did not fail as expected".into());
    }

    Ok(())
}

/// What every component check shares: the evaluated snapshot, the original tree and its targets.
struct Graph<'a> {
    snapshot: &'a Json,
    root: PathBuf,
    env: Env,
    original: PathBuf,
    targets: BTreeMap<String, String>,
}

impl Graph<'_> {
    fn check(&self, name: &str, package: &Json) -> Result<()> {
        let (cargo, env, original) = (text(self.snapshot, "cargo"), &self.env, &self.original);
        let target = self.root.join(name);
        phase("materialize", name, || {
            materialize(Path::new(text(package, "source")), &target)
        })?;
        phase("post-patch", name, || {
            run(
                &["bash", "-eu", "-c", text(package, "postPatch")],
                Some(&target),
                None,
            )
            .map(drop)
        })?;
        phase("metadata", name, || {
            if targets(cargo, &target, env)? != self.targets {
                return Err(format!("Cargo target discovery changed for {name}"));
            }

            Ok(())
        })?;
        phase("source-bytes", name, || {
            let scope = package.get("scope");
            for key in ["selected", "resources"] {
                let Json::Arr(paths) = scope.get(key) else {
                    return Err(format!("missing {key} for {name}"));
                };

                for path in paths {
                    let path = Path::new(
                        path.as_str()
                            .ok_or("invalid path in component source scope")?,
                    );
                    same_files(original, &target, path)?;
                }
            }
            Ok(())
        })?;
        let flags: Vec<&str> = package
            .get("cargoBuildFlags")
            .items()
            .iter()
            .filter_map(Json::as_str)
            .collect();
        let command = tree_command(cargo, &flags);
        let tree = |dir: &Path| {
            run(&command, Some(dir), Some(env))
                .map(|out| out.replace(&dir.display().to_string(), "SOURCE"))
        };
        let expected = phase("tree-original", name, || tree(original))?;
        let actual = phase("tree-filtered", name, || tree(&target))?;

        phase("graph-assertions", name, || {
            if actual == expected {
                Ok(())
            } else {
                Err(format!("Cargo feature/dependency graph changed for {name}"))
            }
        })?;
        phase("lockfile-bytes", name, || {
            let (a, b) = (
                fs::read(original.join("Cargo.lock")),
                fs::read(target.join("Cargo.lock")),
            );

            if a.is_ok() && a.ok() == b.ok() {
                Ok(())
            } else {
                Err(format!("Cargo.lock bytes differ for {name}"))
            }
        })?;

        if name == "stilra-profile" {
            phase("poison-target", name, || {
                check_poison(self.snapshot, &target)
            })?;
        }

        phase("component-cleanup", name, || {
            io(fs::remove_dir_all(&target), "cleanup")
        })
    }
}

pub fn check_graphs(snapshot: &Json, temporary: &Path) -> Result<()> {
    let (root, env) = phase("graph-setup", "all", || {
        let root = temporary.join("graphs");
        io(fs::create_dir_all(root.join(".cargo")), "graph setup")?;
        let vendor = text(snapshot, "vendor");
        let config = io(
            fs::read_to_string(Path::new(vendor).join(".cargo/config.toml")),
            "vendor config",
        )?;
        let quoted = Json::Str(vendor.into()).write();
        let config = config.replace("@vendor@", vendor).replace(
            "directory = \"cargo-vendor-dir\"",
            &format!("directory = {quoted}"),
        );
        io(
            fs::write(root.join(".cargo/config.toml"), config),
            "graph config",
        )?;
        let env = Env {
            cargo_home: root.join("cargo-home"),
            rustc: text(snapshot, "rustc").into(),
        };

        Ok((root, env))
    })?;
    let original = root.join("original");
    phase("materialize", "original", || {
        materialize(Path::new(text(snapshot, "fullSource")), &original)
    })?;
    let targets = phase("metadata", "original", || {
        targets(text(snapshot, "cargo"), &original, &env)
    })?;
    let graph = Graph {
        snapshot,
        root,
        env,
        original,
        targets,
    };
    let components = snapshot.get("packages").fields();

    for (name, package) in components {
        graph.check(name, package)?;
    }

    println!(
        "Cargo graphs: {} components preserve real source and isolated default features",
        components.len()
    );

    Ok(())
}

#[cfg(test)]
mod source_byte_tests {
    use super::*;
    use crate::common::testing::TempDir;

    #[test]
    fn selected_resources_require_complete_identical_bytes() {
        let from = TempDir::new("source-graph-original");
        let filtered = TempDir::new("source-graph-filtered");
        let path = Path::new("assets/resource");
        assert!(same_files(from.path(), filtered.path(), path).is_err());
        from.write("assets/resource", "original");
        assert!(same_files(from.path(), filtered.path(), path).is_err());
        filtered.write("assets/resource", "different");
        assert!(same_files(from.path(), filtered.path(), path).is_err());
        filtered.write("assets/resource", "original");
        assert!(same_files(from.path(), filtered.path(), path).is_ok());
    }
}
