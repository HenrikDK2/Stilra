//! Validate the committed SPIR-V against its GLSL sources with the pinned `glslangValidator` and
//! `spirv-val`. `check-shaders --write` rebuilds the committed binaries.

use crate::common::{Result, finish, repo};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const DIRECTORY: &str = "libs/platform/sys-vulkan/shaders";

/// Sources in validation order: vertex shaders, then fragment shaders, each sorted.
fn inventory(directory: &Path, write: bool) -> Result<Vec<String>> {
    let error = |e| format!("{}: {e}", directory.display());
    let mut sources = BTreeSet::new();
    let mut binaries = BTreeSet::new();

    for entry in std::fs::read_dir(directory).map_err(error)? {
        let entry = entry.map_err(error)?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| format!("invalid shader filename {name:?}"))?;
        let source = name.strip_suffix(".spv").unwrap_or(name);
        if !matches!(
            Path::new(source).extension().and_then(|v| v.to_str()),
            Some("vert" | "frag")
        ) {
            continue;
        }

        if !entry.file_type().map_err(error)?.is_file() {
            return Err(format!(
                "{}: expected a regular shader file",
                entry.path().display()
            ));
        }

        if name == source {
            sources.insert(source.to_owned());
        } else {
            binaries.insert(source.to_owned());
        }
    }

    if sources.is_empty() {
        return Err(format!("{}: no shader sources", directory.display()));
    }

    let missing: Vec<_> = sources.difference(&binaries).collect();
    let orphaned: Vec<_> = binaries.difference(&sources).collect();
    if (!write && !missing.is_empty()) || !orphaned.is_empty() {
        return Err(format!(
            "shader pairs: missing binaries {missing:?}; orphan binaries {orphaned:?}"
        ));
    }

    let mut names: Vec<_> = sources.into_iter().collect();
    names.sort_by_key(|name| !name.ends_with(".vert"));
    Ok(names)
}

fn tool(program: &str, args: &[&str], directory: &Path) -> Result<()> {
    let status = Command::new(program)
        .args(args)
        .current_dir(directory)
        .status()
        .map_err(|error| format!("{program}: {error}"))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} failed for {}", args.join(" ")))
    }
}

/// Compiles and validates `source` into `output`.
fn build(directory: &Path, source: &str, output: &Path) -> Result<()> {
    let output = output.to_string_lossy();

    tool(
        "glslangValidator",
        &[
            "--quiet",
            "--target-env",
            "vulkan1.0",
            "-V",
            source,
            "-o",
            &output,
        ],
        directory,
    )?;

    tool(
        "spirv-val",
        &["--target-env", "vulkan1.0", &output],
        directory,
    )
}

fn compare(directory: &Path, scratch: &Path, source: &str) -> Result<()> {
    let built = scratch.join(format!("{source}.spv"));

    build(directory, source, &built)?;

    let expected = directory.join(format!("{source}.spv"));
    let read = |path: &Path| std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
    let same = read(&built)? == read(&expected)?;

    if same {
        Ok(())
    } else {
        Err(format!(
            "{} is stale: rebuild with `check-shaders --write`",
            expected.display()
        ))
    }
}

pub fn check() -> Result<()> {
    run_mode(false)
}

fn run_mode(write: bool) -> Result<()> {
    let directory: PathBuf = repo::root().join(DIRECTORY);
    let names = inventory(&directory, write)?;
    let scratch = crate::common::persist::Scratch::new(&std::env::temp_dir(), "stilra-shaders")
        .map_err(|error| format!("shader scratch directory: {error}"))?;
    let scratch = scratch.path();

    if write {
        for name in &names {
            build(&directory, name, &scratch.join(format!("{name}.spv")))?;
        }

        for name in &names {
            let compiled = scratch.join(format!("{name}.spv"));
            let destination = directory.join(format!("{name}.spv"));
            let bytes = std::fs::read(&compiled)
                .map_err(|error| format!("{}: {error}", compiled.display()))?;
            crate::common::persist::write(&destination, &bytes)
                .map_err(|error| format!("{}: {error}", destination.display()))?;
        }
        Ok(())
    } else {
        // Two shaders at a time, as the compiler is mostly serial per file.
        names.chunks(2).try_for_each(|pair| {
            let results: Vec<Result<()>> = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(pair.len());
                for name in pair {
                    handles.push(scope.spawn(|| compare(&directory, scratch, name)));
                }

                handles
                    .into_iter()
                    .map(|handle| handle.join().unwrap_or_else(|_| Err("panicked".into())))
                    .collect()
            });

            results.into_iter().collect::<Result<()>>()
        })
    }
}

pub fn run(args: &[String]) -> ExitCode {
    match args {
        [] => finish(run_mode(false)),
        [flag] if flag == "--write" => finish(run_mode(true)),
        _ => {
            eprintln!("usage: check-shaders [--write]");

            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::TempDir;

    #[test]
    fn shader_inventory_requires_both_directions() {
        let fixture = TempDir::new("shader-pairs");
        assert!(inventory(fixture.path(), false).is_err());
        fixture.write("scene.frag.spv", "binary");
        assert!(inventory(fixture.path(), false).is_err());
        fixture.write("scene.frag", "source");
        assert_eq!(inventory(fixture.path(), false).unwrap(), ["scene.frag"]);
        fixture.write("other.vert", "source");
        assert!(inventory(fixture.path(), false).is_err());
    }
}
