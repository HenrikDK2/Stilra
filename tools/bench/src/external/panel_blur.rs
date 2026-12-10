//! `bench-panel-blur`: rail blur (ext_background_effect_v1) over a photo wallpaper in private
//! headless sessions (port of scripts/bench/bench-panel-blur).
//!
//! Rows per output size: cold compose (every region tile built), hover redraws over a static
//! background (blur must recompute nothing), a fading wallpaper behind the rail (tiles rebuild
//! per frame), a terminal beside the rail, idle wakeups and compositor PSS.

use super::deadline::Deadline;
use super::panel_blur_scenes::{
    Options, animated_background, static_background, window_beside_panel,
};

use crate::common::{Result, finish};
use std::path::Path;

const SIZES: [&str; 2] = ["1920x1080", "5120x1440"];
const SCENARIOS: [&str; 3] = [
    "static_background",
    "animated_background",
    "window_beside_panel",
];
const USAGE: &str = "usage: bench-panel-blur RELEASE [--smoke] [--size S] [--scenario NAME] \
                     [--renderer software|vulkan]";

fn parse(args: &[String]) -> Result<Options> {
    let mut options = Options {
        release: String::new(),
        smoke: false,
        size: None,
        scenario: None,
        renderer: "software".to_owned(),
    };

    let mut rest = args.iter();

    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--smoke" => options.smoke = true,
            "--size" => options.size = Some(rest.next().ok_or(USAGE)?.clone()),
            "--scenario" => options.scenario = Some(rest.next().ok_or(USAGE)?.clone()),
            "--renderer" => {
                let value = rest.next().ok_or(USAGE)?;

                if !["software", "vulkan"].contains(&value.as_str()) {
                    return Err(format!("{USAGE}\nerror: invalid renderer {value:?}"));
                }

                options.renderer = value.clone();
            }
            flag if flag.starts_with("--") => return Err(format!("{USAGE}\nunrecognized {flag}")),
            path => options.release = path.to_owned(),
        }
    }

    if options.release.is_empty() {
        return Err(USAGE.to_owned());
    }

    Ok(options)
}

pub fn run(args: &[String]) -> std::process::ExitCode {
    finish(body(args))
}

fn body(args: &[String]) -> Result<()> {
    let mut options = parse(args)?;
    options.release = Path::new(&options.release)
        .canonicalize()
        .map_err(|e| e.to_string())?
        .display()
        .to_string();
    let sizes: Vec<&str> = options
        .size
        .as_deref()
        .map_or(SIZES.to_vec(), |size| vec![size]);

    for size in sizes {
        for name in SCENARIOS {
            if options
                .scenario
                .as_deref()
                .is_some_and(|wanted| wanted != name)
            {
                continue;
            }

            let _deadline = Deadline::arm(120, "panel blur benchmark");

            let row = match name {
                "static_background" => static_background(&options, size)?,
                "animated_background" => animated_background(&options, size)?,
                _ => window_beside_panel(&options, size)?,
            };

            println!("{}", row.write());
        }
    }

    Ok(())
}
