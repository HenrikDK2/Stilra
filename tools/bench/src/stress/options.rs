use super::{Mix, PathBuf, Result};

const USAGE: &str = concat!(
    "usage: bench-stress BIN_DIR [--windows N] [--firefox N] [--files N] [--terminals N] ",
    "[--workspaces N] [--rounds N] [--size WxH] [--scale S] [--no-perf] [--desktop-only | --focus-only] [--out DIR]"
);
pub(super) struct Options {
    pub(super) desktop_only: bool,
    pub(super) focus_only: bool,
    pub(super) bin: PathBuf,
    pub(super) mix: Mix,
    pub(super) workspaces: usize,
    pub(super) rounds: usize,
    pub(super) size: String,
    pub(super) scale: String,
    pub(super) perf: bool,
    pub(super) out: PathBuf,
}

pub(super) fn parse(args: &[String]) -> Result<Options> {
    let bin = PathBuf::from(args.first().ok_or(USAGE)?);
    let mut options = Options {
        desktop_only: false,
        focus_only: false,
        bin: bin
            .canonicalize()
            .map_err(|e| format!("{}: {e}", bin.display()))?,
        mix: Mix {
            windows: 100,
            firefox: 3,
            files: 4,
            terminals: 6,
        },
        workspaces: 5,
        rounds: 2,
        size: "5120x1440".into(),
        scale: "1.15".into(),
        perf: true,
        out: PathBuf::from(".target/stress"),
    };

    let mut rest = args[1..].iter();

    while let Some(flag) = rest.next() {
        if flag == "--desktop-only" {
            options.desktop_only = true;
            continue;
        }
        if flag == "--focus-only" {
            options.focus_only = true;
            continue;
        }
        if flag == "--no-perf" {
            options.perf = false;
            continue;
        }

        let value = rest
            .next()
            .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))?;
        let count = || value.parse::<usize>().map_err(|e| format!("{flag}: {e}"));

        match flag.as_str() {
            "--windows" => options.mix.windows = count()?,
            "--firefox" => options.mix.firefox = count()?,
            "--files" => options.mix.files = count()?,
            "--terminals" => options.mix.terminals = count()?,
            "--workspaces" => options.workspaces = count()?.clamp(1, 9),
            "--rounds" => options.rounds = count()?,
            "--size" => options.size = value.clone(),
            "--scale" => options.scale = value.clone(),
            "--out" => options.out = PathBuf::from(value),
            _ => return Err(format!("unknown flag {flag}\n{USAGE}")),
        }
    }

    if options.focus_only && options.desktop_only {
        return Err(USAGE.into());
    }
    Ok(options)
}
