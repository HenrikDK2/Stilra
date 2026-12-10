//! Command-line flags of `bench-ab` (argparse of scripts/bench/bench-ab).

use super::Args;
use crate::common::Result;
use crate::driver::GRAB_SCENARIOS;
use crate::stage::public as stage;
use std::path::PathBuf;

const MIN_EDGE: u32 = 5;
const MAX_EDGE: u32 = 8192;
const DEFAULT_SIZE: &str = "1920x1080";
const RENDERERS: [&str; 2] = ["software", "vulkan"];

/// Commit scenarios of the shared client helper; the other scenarios drive the latency driver.
pub const COMMIT_SDR: &str = "client-commit";
pub const COMMIT_HDR_SDR: &str = "client-commit-hdr-sdr";
pub const COMMIT_PQ: &str = "client-commit-hdr-pq";
pub const COMMIT: [&str; 3] = [COMMIT_SDR, COMMIT_HDR_SDR, COMMIT_PQ];

/// Every flag of `bench-ab` besides the two positional sides and the scenario.
pub struct Options {
    pub inner: Args,
    pub report_dir: Option<PathBuf>,
    pub positional: Vec<String>,
    pub size: String,
    pub effects: bool,
    pub load: bool,
    pub renderer: Option<String>,
    pub renderer_given: bool,
    pub helper: Option<PathBuf>,
    pub flow_client: Option<PathBuf>,
}

/// True for `WIDTHxHEIGHT` with each edge in 5..=8192 and no leading zero.
pub fn valid_size(size: &str) -> bool {
    let edges: Vec<&str> = size.split('x').collect();
    let digits = |edge: &&str| {
        !edge.starts_with('0') && edge.len() <= 4 && edge.bytes().all(|b| b.is_ascii_digit())
    };

    edges.len() == 2
        && edges.iter().all(digits)
        && edges.iter().all(|edge| {
            edge.parse::<u32>()
                .is_ok_and(|n| (MIN_EDGE..=MAX_EDGE).contains(&n))
        })
}

/// True for the scenarios `bench-ab` accepts without `--area`.
pub fn known_scenario(name: &str) -> bool {
    COMMIT.contains(&name) || name == "focus" || name == "launch" || GRAB_SCENARIOS.contains(&name)
}

fn number(flag: &str, text: &str) -> Result<usize> {
    text.parse()
        .map_err(|_| format!("error: {flag} needs an integer, got {text:?}"))
}

fn value(args: &[String], at: &mut usize, flag: &str) -> Result<String> {
    *at += 1;
    args.get(*at)
        .cloned()
        .ok_or_else(|| format!("error: {flag} needs a value"))
}

fn environment(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|text| !text.is_empty())
}

/// Parse the flags; words that are not flags come back in `positional`.
pub fn options(args: &[String]) -> Result<Options> {
    let mut found = Options {
        inner: Args::default(),
        report_dir: None,
        positional: Vec::new(),
        size: environment("WM_BENCH_SIZE").unwrap_or_else(|| DEFAULT_SIZE.to_owned()),
        effects: false,
        load: false,
        renderer: environment("WM_BENCH_RENDERER"),
        renderer_given: false,
        helper: None,
        flow_client: None,
    };

    let mut at = 0;

    while at < args.len() {
        let flag = args[at].clone();
        let text = |at: &mut usize| value(args, at, &flag);

        match flag.as_str() {
            "--area" => found.inner.area = Some(stage::checked_area(&text(&mut at)?)?),
            "--full" => found.inner.full = true,
            "-n" | "--pairs" => found.inner.repeats = Some(number(&flag, &text(&mut at)?)?),
            "--iterations" => found.inner.count = Some(number(&flag, &text(&mut at)?)?),
            "--report-dir" => found.report_dir = Some(PathBuf::from(text(&mut at)?)),
            "--only" => found.inner.only.push(text(&mut at)?),
            "--size" => found.size = text(&mut at)?,
            "--renderer" => {
                let name = text(&mut at)?;

                if !RENDERERS.contains(&name.as_str()) {
                    return Err(format!("error: invalid --renderer {name:?}"));
                }

                (found.renderer, found.renderer_given) = (Some(name), true);
            }
            "--helper" => found.helper = Some(PathBuf::from(text(&mut at)?)),
            "--flow-client" => found.flow_client = Some(PathBuf::from(text(&mut at)?)),
            "--effects" => found.effects = true,
            "--load" => found.load = true,
            other if other.starts_with('-') && other != "-" => {
                return Err(format!("error: unrecognized argument {other:?}"));
            }
            other => found.positional.push(other.to_owned()),
        }

        at += 1;
    }

    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn sizes_are_bounded() {
        assert!(valid_size("1920x1080"));
        assert!(!valid_size("4x1080") && !valid_size("9000x1080"));
        assert!(!valid_size("01920x10") && !valid_size("1920"));
    }

    #[test]
    fn scenario_names_cover_commit_latency_and_grabs() {
        assert!(known_scenario("client-commit-hdr-pq") && known_scenario("focus"));
        assert!(known_scenario("drag-tile-preview") && !known_scenario("color"));
    }

    #[test]
    fn scenario_flags_are_kept() {
        let text = "a b focus --size 800x600 --effects --load --renderer vulkan -n 3";
        let found = options(&words(text)).ok();

        assert_eq!(
            found.map(|o| (o.positional.len(), o.size, o.effects, o.load, o.renderer)),
            Some((3, "800x600".into(), true, true, Some("vulkan".into())))
        );
        assert!(options(&words("a b focus --renderer metal")).is_err());
        assert!(options(&words("a b focus --bogus")).is_err());
    }
}
