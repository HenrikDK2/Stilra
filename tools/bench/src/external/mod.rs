//! Benchmarks of the standalone apps and the swipe gesture: `bench-swipe` and the adapters that
//! feed their rows to the stage-2 report (ports of bench_swipe.py and bench_area_apps.py).

pub mod area;
pub mod capture_apps;
pub mod clock;
pub mod deadline;
pub mod files;
pub mod files_compress;
pub mod files_copy;
pub mod files_run;
pub mod images;
pub mod pad;
pub mod panel;
pub mod panel_blur;
pub mod panel_blur_frames;
pub mod panel_blur_scenes;
pub mod panel_fixture;
pub mod panel_io;
pub mod panel_run;
pub mod panel_steps;
pub mod panel_switch;
pub mod pulse;
pub mod swipe;
pub mod swipe_rows;
pub mod thumbs;

use crate::common::Result;
use crate::common::json::Json;
use std::io::BufRead;

use std::path::PathBuf;

/// Command line of `bench-swipe`: `RELEASE --output F [--binary B]...`.
pub struct Cli {
    pub release: PathBuf,
    pub binaries: Vec<PathBuf>,
    pub outputs: Vec<PathBuf>,
    pub samples: usize,
    pub repeats: usize,
    pub sizes: Vec<String>,
    pub renderers: Vec<String>,
    pub stream_rows: bool,
}

fn choice(value: &str, flag: &str, choices: &[&str]) -> Result<String> {
    if !choices.contains(&value) {
        return Err(format!(
            "error: argument {flag}: invalid choice: {value:?} (choose from {})",
            choices.join(", ")
        ));
    }

    Ok(value.to_owned())
}

impl Cli {
    pub fn parse(
        args: &[String],
        program: &str,
        sizes: &[&str],
        renderers: &[&str],
    ) -> Result<Cli> {
        let mut cli = Cli {
            release: PathBuf::new(),
            binaries: Vec::new(),
            outputs: Vec::new(),
            samples: 1000,
            repeats: 8,
            sizes: Vec::new(),
            renderers: Vec::new(),
            stream_rows: false,
        };

        let usage = format!("usage: {program} RELEASE --output F [--binary B] [--samples N]");
        let mut positional = Vec::new();
        let mut at = 0;

        while at < args.len() {
            let flag = args[at].as_str();

            if flag == "--stream-rows" {
                cli.stream_rows = true;
                at += 1;
                continue;
            }

            if !flag.starts_with("--") {
                positional.push(PathBuf::from(flag));
                at += 1;
                continue;
            }

            let value = args
                .get(at + 1)
                .ok_or_else(|| format!("{usage}\nerror: argument {flag}: expected one argument"))?;
            at += 2;

            match flag {
                "--binary" => cli.binaries.push(PathBuf::from(value)),
                "--output" => cli.outputs.push(PathBuf::from(value)),
                "--samples" => cli.samples = count(value, flag)?,
                "--repeats" => cli.repeats = count(value, flag)?,
                "--size" => cli.sizes.push(choice(value, flag, sizes)?),
                "--renderer" => cli.renderers.push(choice(value, flag, renderers)?),
                other => return Err(format!("{usage}\nerror: unrecognized arguments: {other}")),
            }
        }

        cli.release = match positional.as_slice() {
            [release] => release.clone(),
            _ => return Err(format!("{usage}\nerror: expected one release directory")),
        };

        if cli.outputs.is_empty() {
            return Err(format!(
                "{usage}\nerror: the following arguments are required: --output"
            ));
        }

        Ok(cli)
    }
}

fn count(value: &str, flag: &str) -> Result<usize> {
    value
        .parse()
        .map_err(|_| format!("error: argument {flag}: invalid int value: {value:?}"))
}

pub fn positive(value: usize, name: &str) -> Result<()> {
    if value < 1 {
        return Err(format!("error: {name} must be positive"));
    }

    Ok(())
}

/// Read lines until one equals `expected` (surrounding whitespace ignored).
pub fn exact_line(stream: &mut impl BufRead, expected: &str) -> Result<String> {
    let mut seen = Vec::new();
    let mut raw = String::new();

    loop {
        raw.clear();

        if stream.read_line(&mut raw).map_err(|e| e.to_string())? == 0 {
            return Err(format!("EOF waiting for {expected:?}\n{}", seen.join("")));
        }

        if raw.trim() == expected {
            return Ok(raw.clone());
        }

        seen.push(raw.clone());

        if seen.len() > 48 {
            seen.remove(0);
        }
    }
}

/// Read lines until `accept` holds for one (lossy UTF-8); the error carries the last lines.
pub fn wait_match(
    stream: &mut impl BufRead,
    label: &str,
    accept: impl Fn(&str) -> bool,
) -> Result<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut raw = Vec::new();

    loop {
        raw.clear();

        if stream
            .read_until(b'\n', &mut raw)
            .map_err(|e| e.to_string())?
            == 0
        {
            return Err(format!("EOF waiting for {label}\n{}", seen.join("")));
        }

        let text = String::from_utf8_lossy(&raw).into_owned();

        if accept(&text) {
            return Ok(text);
        }

        seen.push(text);

        if seen.len() > 48 {
            seen.remove(0);
        }
    }
}

/// Read lines until one matches the regular expression `pattern`.
pub fn wait_re(stream: &mut impl BufRead, pattern: &'static str) -> Result<String> {
    let regex = crate::common::rx::re(pattern);

    wait_match(stream, pattern, |text| regex.is_match(text))
}

/// The nanoseconds after `ns=` in a trace line, in milliseconds to three decimals.
pub fn millis(trace: &str) -> Result<f64> {
    let tail = trace.rsplit("ns=").next().unwrap_or_default();
    let ns: f64 = tail
        .split_whitespace()
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("no ns= in {trace:?}"))?;

    Ok((ns / 1e6 * 1000.0).round() / 1000.0)
}

/// `WIDTHxHEIGHT` as numbers.
pub fn size_of(size: &str) -> Result<(usize, usize)> {
    let (width, height) = size
        .split_once('x')
        .ok_or_else(|| format!("bad size {size:?}"))?;
    let number = |text: &str| text.parse().map_err(|_| format!("bad size {size:?}"));

    Ok((number(width)?, number(height)?))
}

pub fn number(value: f64) -> Json {
    Json::Num(value)
}
