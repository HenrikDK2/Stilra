//! Validate the committed SPIR-V against its GLSL sources with the pinned `glslangValidator` and
//! `spirv-val`. `check-shaders --write` rebuilds the committed binaries.

use crate::common::{Result, finish, repo};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const DIRECTORY: &str = "libs/platform/sys-vulkan/shaders";

/// Sources in validation order: vertex shaders, then fragment shaders, each sorted.
fn sources(directory: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();

    for extension in ["vert", "frag"] {
        let mut group: Vec<String> = std::fs::read_dir(directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| Path::new(name).extension().is_some_and(|e| e == extension))
            .collect();

        group.sort_unstable();
        names.extend(group);
    }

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
    let same = std::fs::read(&built).ok() == std::fs::read(&expected).ok();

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
    let names = sources(&directory)?;
    let scratch = std::env::temp_dir().join(format!("stilra-shaders-{}", std::process::id()));

    std::fs::create_dir_all(&scratch).map_err(|error| error.to_string())?;

    let result = if write {
        names.iter().try_for_each(|name| {
            let built = scratch.join(format!("{name}.spv"));

            build(&directory, name, &built)?;
            std::fs::copy(&built, directory.join(format!("{name}.spv")))
                .map(drop)
                .map_err(|error| format!("{name}.spv: {error}"))
        })
    } else {
        // Two shaders at a time, as the compiler is mostly serial per file.
        names.chunks(2).try_for_each(|pair| {
            let results: Vec<Result<()>> = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(pair.len());
                for name in pair {
                    handles.push(scope.spawn(|| compare(&directory, &scratch, name)));
                }

                handles
                    .into_iter()
                    .map(|handle| handle.join().unwrap_or_else(|_| Err("panicked".into())))
                    .collect()
            });

            results.into_iter().collect::<Result<()>>()
        })
    };

    drop(std::fs::remove_dir_all(&scratch));

    result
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
