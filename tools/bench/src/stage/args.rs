//! Command lines of `bench` and `bench-stage2` (the argparse definitions of the Python scripts).

use super::suite::{AREA_ALIASES, AREAS, OUTPUT_SIZES, area_name, scenario_names};
use crate::common::Result;
use std::path::PathBuf;

/// Switches only `bench-stage2` accepts.
#[derive(Default)]
pub struct Stage {
    pub smoke: bool,
    pub input_trace: bool,
    pub gpu_dmabuf: bool,
}

/// `Outer` holds the host slot and runs the sandbox; `Inner` measures inside it.
#[derive(Default, PartialEq)]
pub enum Role {
    #[default]
    Outer,
    Inner,
}

#[derive(Default)]
pub struct Args {
    pub mode: Option<String>,
    pub area: Option<String>,
    pub full: bool,
    pub output: Option<PathBuf>,
    pub release_dir: Option<PathBuf>,
    pub software_only: bool,
    pub competitors: bool,
    pub stage: Stage,
    pub role: Role,
    pub sizes: Vec<String>,
    pub only: Vec<String>,
}

fn value<'a>(args: &'a [String], at: &mut usize, flag: &str) -> Result<&'a str> {
    *at += 1;

    args.get(*at)
        .map(String::as_str)
        .ok_or_else(|| format!("error: {flag} needs a value"))
}

/// Parse the flags shared by both commands; `stage2` also accepts its extra flags.
pub fn parse(args: &[String], stage2: bool) -> Result<Args> {
    let mut parsed = Args::default();
    let mut at = 0;

    while at < args.len() {
        let flag = args[at].as_str();

        match flag {
            "--area" => {
                let name = area_name(value(args, &mut at, flag)?);

                if !AREAS.contains(&name) {
                    return Err(format!(
                        "error: invalid --area {name:?}; choose from {}",
                        AREAS.join(", ")
                    ));
                }

                parsed.area = Some(name.to_owned());
            }
            "--full" => parsed.full = true,
            "--list-areas" => {
                let aliases = AREA_ALIASES.iter().map(|(a, _)| *a);
                println!(
                    "{}",
                    AREAS
                        .iter()
                        .copied()
                        .chain(aliases)
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                std::process::exit(0);
            }
            "--release-dir" => parsed.release_dir = Some(value(args, &mut at, flag)?.into()),
            "--output" => parsed.output = Some(value(args, &mut at, flag)?.into()),
            "--software-only" => parsed.software_only = true,
            "--competitors" if !stage2 => parsed.competitors = true,
            "--gpu-dmabuf" if stage2 => parsed.stage.gpu_dmabuf = true,
            "--smoke" if stage2 => parsed.stage.smoke = true,
            "--input-trace" if stage2 => parsed.stage.input_trace = true,
            "--keep-checkpoint" if stage2 => {}
            "--inner" if stage2 => parsed.role = Role::Inner,
            "--size" if stage2 => {
                let size = value(args, &mut at, flag)?;

                if !OUTPUT_SIZES.contains(&size) {
                    return Err(format!(
                        "error: invalid --size {size:?}; choose from {}",
                        OUTPUT_SIZES.join(", ")
                    ));
                }

                parsed.sizes.push(size.to_owned());
            }
            "--only" if stage2 => {
                let name = value(args, &mut at, flag)?;
                let known = scenario_names(None)
                    .into_iter()
                    .chain(scenario_names(Some("color")))
                    .chain(scenario_names(Some("startup")))
                    .any(|n| n == name);

                if !known {
                    return Err(format!("error: invalid --only {name:?}"));
                }

                parsed.only.push(name.to_owned());
            }
            other if !stage2 && !other.starts_with('-') && parsed.mode.is_none() => {
                if !["quick", "output-color", "effects", "capture"].contains(&other) {
                    return Err(format!(
                        "error: invalid mode {other:?}; choose from the listed modes"
                    ));
                }

                parsed.mode = Some(other.to_owned());
            }
            other => return Err(format!("error: unrecognized argument {other:?}")),
        }

        at += 1;
    }

    Ok(parsed)
}
