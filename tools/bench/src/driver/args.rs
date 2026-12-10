//! Command line of `bench-driver` (argv of the former driver.py minus the program name).

use std::path::PathBuf;

const MIN_EDGE: u32 = 5;
const MAX_EDGE: u32 = 8192;
pub const DEFAULT_SIZE: &str = "800x600";
pub const GRAB_SCENARIOS: [&str; 4] = [
    "drag",
    "drag-over-tile",
    "drag-tile-preview",
    "resize-visible-edge",
];

#[derive(Debug, PartialEq)]
pub enum Command {
    Latency {
        scenario: String,
        iterations: usize,
        load: bool,
        smoke: bool,
        cpu: bool,
    },
    Resources,
}

#[derive(Debug, PartialEq)]
pub struct Args {
    pub command: Command,
    pub output: Option<PathBuf>,
    pub size: String,
}

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Command::Latency { .. } => "latency",
            Command::Resources => "resources",
        }
    }
}

/// True for WIDTHxHEIGHT with each edge in the supported range.
pub fn size_is_valid(size: &str) -> bool {
    let Some((width, height)) = size.split_once('x') else {
        return false;
    };

    let edge = |text: &str| {
        let digits = text.starts_with(|c: char| c.is_ascii_digit() && c != '0')
            && text.bytes().all(|b| b.is_ascii_digit());

        digits
            .then(|| text.parse::<u32>().ok())
            .flatten()
            .is_some_and(|value| (MIN_EDGE..=MAX_EDGE).contains(&value))
    };

    edge(width) && edge(height)
}

/// Flag values may be `--flag value` or `--flag=value`.
fn take(
    flag: &str,
    value: Option<&str>,
    rest: &mut std::slice::Iter<String>,
) -> Result<String, String> {
    match value {
        Some(text) => Ok(text.to_owned()),
        None => rest
            .next()
            .cloned()
            .ok_or_else(|| format!("argument {flag}: expected one argument")),
    }
}

/// Parse and validate `latency|resources` arguments; `default_size` applies without `--size`.
pub fn parse(argv: &[String], default_size: &str) -> Result<Args, String> {
    let (name, flags) = argv
        .split_first()
        .ok_or("the following arguments are required: command")?;
    let latency = match name.as_str() {
        "latency" => true,
        "resources" => false,
        other => {
            return Err(format!(
                "invalid choice: {other} (choose latency, resources)"
            ));
        }
    };

    let (mut scenario, mut iterations, mut load, mut smoke) = (None, None, false, false);
    let mut cpu = false;
    let (mut output, mut size) = (None, default_size.to_owned());
    let mut rest = flags.iter();

    while let Some(word) = rest.next() {
        let (flag, inline) = match word.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            _ => (word.as_str(), None),
        };

        match flag {
            "--output" => output = Some(PathBuf::from(take(flag, inline, &mut rest)?)),
            "--size" => size = take(flag, inline, &mut rest)?,
            "--scenario" if latency => scenario = Some(take(flag, inline, &mut rest)?),
            "--iterations" if latency => {
                let text = take(flag, inline, &mut rest)?;
                iterations =
                    Some(text.parse::<i64>().map_err(|_| {
                        format!("argument --iterations: invalid int value: {text}")
                    })?);
            }
            "--load" if latency && inline.is_none() => load = true,
            "--smoke" if latency && inline.is_none() => smoke = true,
            "--cpu" if latency && inline.is_none() => cpu = true,
            _ => return Err(format!("unrecognized arguments: {word}")),
        }
    }

    if !size_is_valid(&size) {
        return Err("invalid output size".into());
    }

    let command = if latency {
        let scenario = scenario.ok_or("the following arguments are required: --scenario")?;
        let valid = scenario == "focus" || scenario == "launch";

        if !valid && !GRAB_SCENARIOS.contains(&scenario.as_str()) {
            return Err(format!("argument --scenario: invalid choice: {scenario}"));
        }

        let iterations = iterations.ok_or("the following arguments are required: --iterations")?;

        if iterations < 1 {
            return Err("iterations must be positive".into());
        }

        Command::Latency {
            scenario,
            iterations: iterations as usize,
            load,
            smoke,
            cpu,
        }
    } else {
        Command::Resources
    };

    Ok(Args {
        command,
        output,
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn latency_flags_parse() {
        let args = parse(
            &words("latency --scenario drag --iterations=5 --load --size 64x48"),
            "1x1",
        )
        .unwrap();

        assert_eq!(args.size, "64x48");
        assert_eq!(
            args.command,
            Command::Latency {
                scenario: "drag".into(),
                iterations: 5,
                load: true,
                smoke: false,
                cpu: false
            }
        );
    }

    #[test]
    fn invalid_input_is_rejected() {
        let latency = |tail: &str| parse(&words(&format!("latency {tail}")), DEFAULT_SIZE);

        assert!(latency("--scenario focus --iterations 0").is_err());
        assert!(latency("--scenario nope --iterations 3").is_err());
        assert!(latency("--scenario focus").is_err());
        assert!(latency("--scenario focus --iterations 3 --size 4x9").is_err());
        assert!(latency("--scenario focus --iterations 3 --size 08192x10").is_err());
        assert!(latency("--scenario focus --iterations 3 --size 8193x10").is_err());
        assert!(parse(&words("resources --load"), DEFAULT_SIZE).is_err());
        assert!(parse(&words("xwayland"), DEFAULT_SIZE).is_err());
        assert!(parse(&words("resources --output out.json"), DEFAULT_SIZE).is_ok());
    }
}
