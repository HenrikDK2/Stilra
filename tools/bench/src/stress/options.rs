use super::journey::{self, Journey};
use super::sizing::{self, Explicit, Host, Shape};
use super::{Mix, PathBuf, Result};

#[cfg(test)]
mod tests;

const USAGE: &str = concat!(
    "usage: bench-stress BIN_DIR [--windows N] [--firefox N] [--files N] [--terminals N] ",
    "[--workspaces N] [--rounds N] [--size WxH] [--scale S] [--no-perf] [--panel-services] [--zerotier] [--notify-burst] [--no-services] [--no-probes] [--no-fit] [--quick] [--only NAME] [--opt MASK] ",
    "[--desktop-only | --focus-only | --hidden-workspace | --journey NAME | --smoke] [--render-node /dev/dri/renderD128] [--fixtures DIR] [--out DIR]"
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Mixed,
    Desktop,
    Focus,
    Hidden,
    Journey,
}

pub(super) struct Options {
    pub(super) mode: Mode,
    pub(super) journey: Option<Journey>,
    pub(super) render_node: Option<PathBuf>,
    pub(super) bin: PathBuf,
    pub(super) mix: Mix,
    pub(super) workspaces: usize,
    pub(super) rounds: usize,
    pub(super) size: String,
    pub(super) scale: String,
    pub(super) perf: bool,
    pub(super) workloads: Workloads,
    /// Whether the mixed run is followed by the desktop binding probe and the Firefox focus run.
    pub(super) probes: bool,
    /// `STILRA_OPT` mask for wm and clients: `all`, `none`, `a,b` or `all,-c`.
    pub(super) opt: Option<String>,
    /// The line saying the mix was scaled to the host, when it was.
    pub(super) sizing: Option<String>,
    pub(super) out: PathBuf,
    /// Where a mixed run records bench fixtures (`stilra-fixtures`), when asked.
    pub(super) fixtures: Option<PathBuf>,
}

/// Opt-in service workloads, all off by default.
#[derive(Clone, Copy, Default)]
pub(super) struct Workloads {
    pub(super) panel_services: bool,
    pub(super) zerotier: bool,
    pub(super) notify_burst: bool,
}

impl Workloads {
    /// The first flag given, for error messages.
    fn first(self) -> Option<&'static str> {
        [
            (self.panel_services, "--panel-services"),
            (self.zerotier, "--zerotier"),
            (self.notify_burst, "--notify-burst"),
        ]
        .into_iter()
        .find_map(|(on, flag)| on.then_some(flag))
    }

    /// Whether any workload needs the private system and session buses.
    pub(super) fn any(self) -> bool {
        self.first().is_some()
    }
}

pub(super) fn parse(args: &[String]) -> Result<Options> {
    parse_on(args, sizing::detect())
}

/// `parse` against a given host; `None` keeps the requested mix as is.
pub(super) fn parse_on(args: &[String], host: Option<Host>) -> Result<Options> {
    let bin = PathBuf::from(args.first().ok_or(USAGE)?);
    let mut options = Options {
        mode: Mode::Mixed,
        journey: None,
        render_node: None,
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
        workloads: Workloads::default(),
        probes: true,
        opt: None,
        sizing: None,
        out: PathBuf::from(".target/stress"),
        fixtures: None,
    };
    let expanded = expand(&args[1..])?;
    let mut rest = expanded.iter();
    let mut bare = false;
    let mut fit = true;
    let mut explicit = Explicit::default();
    let mut mixed_flags = Vec::new();
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--desktop-only" => select(&mut options, Mode::Desktop)?,
            "--focus-only" => select(&mut options, Mode::Focus)?,
            "--hidden-workspace" => select(&mut options, Mode::Hidden)?,
            "--smoke" => {
                // About ten seconds on one workspace without perf, for batch preflight.
                select(&mut options, Mode::Journey)?;
                options.journey = Some(Journey::Smoke);
                options.perf = false;
            }
            "--no-perf" => options.perf = false,
            "--panel-services" => options.workloads.panel_services = true,
            "--zerotier" => options.workloads.zerotier = true,
            "--notify-burst" => options.workloads.notify_burst = true,
            "--no-services" => bare = true,
            "--no-probes" => options.probes = false,
            "--no-fit" => fit = false,
            _ => {
                let value = rest
                    .next()
                    .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))?;
                if matches!(
                    flag.as_str(),
                    "--firefox" | "--files" | "--terminals" | "--workspaces" | "--rounds"
                ) {
                    mixed_flags.push(flag.as_str());
                }
                apply_value(&mut options, &mut explicit, flag, value)?;
            }
        }
    }
    let windows_set = explicit.has(Explicit::WINDOWS);
    validate(&mut options, windows_set, &mixed_flags)?;
    if let (true, Mode::Mixed, Some(host)) = (fit, options.mode, host) {
        let want = Shape::of(&options.mix, options.workspaces);
        let (shape, note) = sizing::fit(want, explicit, host);
        (
            options.mix.windows,
            options.mix.firefox,
            options.mix.files,
            options.mix.terminals,
        ) = shape.mix;
        options.workspaces = shape.workspaces;
        options.sizing = note;
    }
    // The panel's services run by default beside the window churn of a mixed run.
    if !bare && options.mode == Mode::Mixed && options.rounds > 0 {
        options.workloads = Workloads {
            panel_services: true,
            zerotier: true,
            notify_burst: true,
        };
    }
    Ok(options)
}

/// Apply a flag that takes a value, recording which mix dimensions the user set.
fn apply_value(
    options: &mut Options,
    explicit: &mut Explicit,
    flag: &str,
    value: &str,
) -> Result<()> {
    let count = || value.parse::<usize>().map_err(|e| format!("{flag}: {e}"));
    match flag {
        "--windows" => {
            options.mix.windows = count()?;
            explicit.set(Explicit::WINDOWS);
        }
        "--firefox" => {
            options.mix.firefox = count()?;
            explicit.set(Explicit::FIREFOX);
        }
        "--files" => {
            options.mix.files = count()?;
            explicit.set(Explicit::FILES);
        }
        "--terminals" => {
            options.mix.terminals = count()?;
            explicit.set(Explicit::TERMINALS);
        }
        "--workspaces" => {
            options.workspaces = count()?.clamp(1, 9);
            explicit.set(Explicit::WORKSPACES);
        }
        "--rounds" => options.rounds = count()?,
        "--size" => options.size = value.to_owned(),
        "--scale" => options.scale = value.to_owned(),
        "--opt" => options.opt = Some(value.to_owned()),
        "--out" => options.out = PathBuf::from(value),
        "--fixtures" => options.fixtures = Some(PathBuf::from(value)),
        "--render-node" => options.render_node = Some(PathBuf::from(value)),
        "--journey" => {
            let named = Journey::parse(value)
                .ok_or_else(|| format!("--journey takes one of: {}", journey::NAMES))?;
            select(options, Mode::Journey)?;
            options.journey = Some(named);
        }
        _ => return Err(format!("unknown flag {flag}\n{USAGE}")),
    }
    Ok(())
}

fn select(options: &mut Options, mode: Mode) -> Result<()> {
    if options.mode != Mode::Mixed && options.mode != mode {
        return Err(USAGE.into());
    }
    options.mode = mode;
    Ok(())
}

fn validate(options: &mut Options, windows_set: bool, mixed_flags: &[&str]) -> Result<()> {
    if options.render_node.is_some() && !matches!(options.mode, Mode::Hidden | Mode::Journey) {
        return Err("--render-node requires --hidden-workspace or --journey".into());
    }
    if let Some(node) = &options.render_node {
        let valid = node
            .to_str()
            .and_then(|path| path.strip_prefix("/dev/dri/renderD"))
            .is_some_and(|number| {
                !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
            });
        if !valid {
            return Err("--render-node requires an absolute /dev/dri/renderD<number> path".into());
        }
    }
    if options.fixtures.is_some() && options.mode != Mode::Mixed {
        return Err("--fixtures requires the mixed desktop run".into());
    }
    if let Some(flag) = options.workloads.first() {
        if options.mode != Mode::Mixed {
            return Err(format!("{flag} requires the mixed desktop run"));
        }
        if options.rounds == 0 {
            return Err(format!("{flag} requires --rounds greater than zero"));
        }
    }
    if options.mode == Mode::Journey {
        if !mixed_flags.is_empty() {
            return Err(format!(
                "--journey does not accept {}",
                mixed_flags.join(", ")
            ));
        }
        options.workspaces = 1;
    }
    if options.mode == Mode::Hidden {
        if !mixed_flags.is_empty() {
            return Err(format!(
                "--hidden-workspace does not accept {}",
                mixed_flags.join(", ")
            ));
        }
        if !windows_set {
            options.mix.windows = 20;
        }
        if options.mix.windows == 0 {
            return Err("--hidden-workspace requires --windows greater than zero".into());
        }
        (
            options.mix.firefox,
            options.mix.files,
            options.mix.terminals,
        ) = (0, 0, 0);
        options.workspaces = 2;
        options.rounds = 1;
    }
    Ok(())
}

/// Name one stage or workload to run alone.
const ONLY: &str = "mixed, desktop, focus, panel, zerotier, notify, smoke, hdr, late-fence, shm-refused, idle-wake, scale2, churn, ux, contend-cpu, contend-io, contend-mem, scale-windows, scale-outputs, scale-hidpi or scale-hdr";

/// Rewrite `--quick` and `--only NAME` into the plain flags they stand for, in place, so later
/// flags still override them.
fn expand(args: &[String]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let words: &[&str] = match flag.as_str() {
            // A short, light run to iterate on: under a minute, no probe sessions.
            "--quick" => &[
                "--windows",
                "16",
                "--workspaces",
                "2",
                "--no-perf",
                "--firefox",
                "0",
                "--files",
                "1",
                "--terminals",
                "2",
                "--rounds",
                "1",
                "--no-probes",
            ],
            "--only" => match rest.next().map(String::as_str) {
                Some("mixed") => &["--no-probes"],
                Some("desktop") => &["--desktop-only"],
                Some("focus") => &["--focus-only"],
                Some("panel") => &["--no-probes", "--no-services", "--panel-services"],
                Some("zerotier") => &["--no-probes", "--no-services", "--zerotier"],
                Some("notify") => &["--no-probes", "--no-services", "--notify-burst"],
                Some(name) if Journey::parse(name).is_some() => {
                    out.extend(["--journey".to_owned(), name.to_owned()]);
                    continue;
                }
                _ => return Err(format!("--only takes one of: {ONLY}")),
            },
            _ => {
                out.push(flag.clone());
                continue;
            }
        };
        out.extend(words.iter().map(|word| (*word).to_owned()));
    }
    Ok(out)
}
