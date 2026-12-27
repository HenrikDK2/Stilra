//! Journeys: short scripted sessions that reach opt switches the mixed run never hits.
//! Each ends with a mid-run profile dump, so switches hit while dumping show in the final one.

mod load;
mod scenes;
mod stress_scenes;

use super::{
    Collector, Input, Kind, Launcher, Options, Phase, Result, Session, measure, memory,
    profile_control, report,
};
use crate::client::Pipes;
use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Journey {
    Smoke,
    Hdr,
    LateFence,
    ShmRefused,
    IdleWake,
    Scale2,
    Churn,
    /// Workspace switches and launcher requests, for the time-to-interactive spans.
    Ux,
    ContendCpu,
    ContendIo,
    ContendMem,
    ScaleWindows,
    ScaleOutputs,
    ScaleHidpi,
    ScaleHdr,
}

const ALL: [(Journey, &str); 15] = [
    (Journey::Smoke, "smoke"),
    (Journey::Hdr, "hdr"),
    (Journey::LateFence, "late-fence"),
    (Journey::ShmRefused, "shm-refused"),
    (Journey::IdleWake, "idle-wake"),
    (Journey::Scale2, "scale2"),
    (Journey::Churn, "churn"),
    (Journey::Ux, "ux"),
    (Journey::ContendCpu, "contend-cpu"),
    (Journey::ContendIo, "contend-io"),
    (Journey::ContendMem, "contend-mem"),
    (Journey::ScaleWindows, "scale-windows"),
    (Journey::ScaleOutputs, "scale-outputs"),
    (Journey::ScaleHidpi, "scale-hidpi"),
    (Journey::ScaleHdr, "scale-hdr"),
];

/// The names `--journey` and `--only` accept.
pub(super) const NAMES: &str = "smoke, hdr, late-fence, shm-refused, idle-wake, scale2, churn, ux, contend-cpu, contend-io, contend-mem, scale-windows, scale-outputs, scale-hidpi or scale-hdr";

impl Journey {
    pub(super) fn parse(name: &str) -> Option<Self> {
        ALL.iter().find(|(_, n)| *n == name).map(|(j, _)| *j)
    }

    pub(super) fn name(self) -> &'static str {
        ALL.iter().find(|(j, _)| *j == self).map_or("", |(_, n)| n)
    }

    /// Why this host cannot run the journey, when it cannot.
    fn unavailable(self, options: &Options) -> Option<String> {
        let gpu = matches!(
            self,
            Self::Hdr | Self::LateFence | Self::ShmRefused | Self::ScaleHdr
        );
        if gpu && options.render_node.is_none() {
            return Some("needs --render-node /dev/dri/renderD<N> (Vulkan renderer)".into());
        }
        let dmabuf = matches!(self, Self::Hdr | Self::LateFence | Self::ScaleHdr);
        if dmabuf && !Path::new("/dev/udmabuf").exists() {
            return Some("needs /dev/udmabuf for dma-buf clients".into());
        }
        None
    }

    /// Output scale and headless output count this journey needs, when not the run's own.
    pub(super) fn setup(self, options: &Options) -> (String, usize) {
        match self {
            Self::ScaleOutputs => (options.scale.clone(), 3),
            Self::ScaleHidpi => ("1.5".into(), 1),
            _ => (options.scale.clone(), 1),
        }
    }
}

/// Three focus moves each way: the input the phases compare across loads.
fn focus_taps(input: &mut Input) -> Result<()> {
    for _ in 0..3 {
        input.tap("Super+Right", 100)?;
        input.tap("Super+Left", 100)?;
    }
    Ok(())
}

/// One running journey: the session, its input and the phases measured so far.
struct Run<'a> {
    session: &'a mut Session,
    input: &'a mut Input,
    launcher: &'a mut Launcher,
    bin: &'a Path,
    pid: u32,
    phases: Vec<Phase>,
}

impl Run<'_> {
    /// Measure `body` as one named phase.
    fn phase(
        &mut self,
        name: &'static str,
        body: impl FnOnce(&mut Input, &mut Session, &mut Launcher) -> Result<()>,
    ) -> Result<()> {
        let (session, launcher) = (&mut *self.session, &mut *self.launcher);
        let phase = measure(name, self.pid, self.input, |input| {
            body(input, session, launcher)
        })?;
        self.phases.push(phase);
        Ok(())
    }

    fn idle(&mut self, name: &'static str, ms: u64) -> Result<()> {
        self.phase(name, |_, _, _| {
            std::thread::sleep(Duration::from_millis(ms));
            Ok(())
        })
    }

    fn focus(&mut self, name: &'static str) -> Result<()> {
        self.phase(name, |input, _, _| focus_taps(input))
    }

    /// Launch fillers `from..from + count` and wait until they have mapped.
    fn fillers(&mut self, from: usize, count: usize) -> Result<()> {
        for index in from..from + count {
            self.launcher.launch(self.session, Kind::Filler(index))?;
            let (x, y) = self.input.at;
            self.input.point(x, y)?;
        }
        self.launcher.wait_for_fillers();
        Ok(())
    }

    /// A `wm-bench` client, ready once it prints `ready`.
    fn client(&mut self, args: &[&str], env: &[(&str, &str)], ready: &'static str) -> Result<u32> {
        let env: Vec<(String, String)> = env
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let pipes = Pipes {
            stdin: false,
            stdout: true,
            stderr: true,
        };
        let mut proc = self
            .session
            .spawn(&self.bin.join("wm-bench"), args, &env, pipes)?;
        let mut out = proc.stdout.take().ok_or("client has no stdout")?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            if crate::client::wait_line(&mut out, ready).is_ok() {
                let _ = tx.send(());
            }
            let _ = std::io::copy(&mut out, &mut std::io::sink());
        });
        if let Some(mut err) = proc.stderr.take() {
            let hdr = args == ["dmabuf", "hdr"];
            std::thread::spawn(move || {
                if let Err(error) = diagnostics(hdr, &mut err, std::io::stderr()) {
                    eprintln!("benchmark client diagnostics: {error}");
                }
            });
        }
        rx.recv_timeout(Duration::from_secs(20))
            .map_err(|_| format!("wm-bench {} never printed {ready}", args.join(" ")))?;
        Ok(proc.pid)
    }

    /// Ask the compositor for a profile dump now and give its asynchronous finish time to run.
    fn dump(&mut self) -> Result<()> {
        let dir = self.session.path.join("journey-dump");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let command = format!("dump {}", dir.display());
        profile_control::request(&self.session.path, "wm-test", &command)?;
        std::thread::sleep(Duration::from_secs(2));
        Ok(())
    }
}

pub(super) fn run(options: &Options) -> Result<Duration> {
    let journey = options.journey.ok_or("--journey needs a name")?;
    if let Some(reason) = journey.unavailable(options) {
        return Err(format!(
            "bench-stress journey {} unavailable: {reason}",
            journey.name()
        ));
    }
    let (scale_text, outputs) = journey.setup(options);
    let scale: f64 = scale_text.parse().map_err(|e| format!("--scale: {e}"))?;
    let idle = journey == Journey::IdleWake;
    let mut config = format!("panel = off\noutput {{\n scale = {scale_text}\n}}\n");
    if idle {
        config.push_str("idle {\n dim = 3s\n}\n");
    }
    let mut env = vec![
        ("WM_TEST_ANIMATIONS", "on"),
        ("WM_TEST_IDLE", if idle { "on" } else { "off" }),
    ];
    if let Some(node) = &options.render_node {
        env.push((
            "WM_VK_RENDER_NODE",
            node.to_str().ok_or("invalid render node")?,
        ));
    }
    let renderer = if options.render_node.is_some() {
        "vulkan"
    } else {
        "software"
    };
    let bin = &options.bin;
    let count = outputs.to_string();
    let mut extra = vec![
        "--size",
        &options.size,
        "--renderer",
        renderer,
        "--outputs",
        &count,
    ];
    let display = options.display.as_ref().map(|display| display.env());
    if let Some(sim) = &display {
        extra.extend(super::sim_display::ARGS);
        env.extend(sim.iter().map(|(name, value)| (*name, value.as_str())));
    }
    let mut session = Session::start(bin, &extra, &env, Some(&config))?;
    let pid = session.wm_pid;
    let mut input = Input::start(&mut session, bin, &options.size, scale)?;
    let mut launcher = Launcher::new(&session, bin)?;
    let cli = Some(bin.join("stilra-profile"));
    let mut collector =
        Collector::start(&session, &[], options.perf, cli, &options.out)?.without_archive();
    input.memory = Some(memory::Context::new(pid, &session.path, &collector.folder));
    println!(
        "bench-stress journey {}: {} at scale {}",
        journey.name(),
        options.size,
        scale_text
    );
    let capture = Instant::now();
    let mut run = Run {
        session: &mut session,
        input: &mut input,
        launcher: &mut launcher,
        bin,
        pid,
        phases: Vec::new(),
    };
    let played = run.play(journey).and_then(|()| run.dump());
    let phases = std::mem::take(&mut run.phases);
    let unconfirmed = launcher.unconfirmed;
    let workload = capture.elapsed();
    let stopped = collector.stop();
    played?;
    stopped?;
    report(&collector.folder, &options.out, &phases, unconfirmed, 0)?;
    Ok(workload)
}

/// Keep the HDR client's presentation feedback separate from stdout readiness.
fn diagnostics(
    hdr: bool,
    input: &mut impl std::io::Read,
    mut out: impl std::io::Write,
) -> std::io::Result<u64> {
    if hdr {
        std::io::copy(input, &mut out)
    } else {
        std::io::copy(input, &mut std::io::sink())
    }
}

#[test]
fn presentation_diagnostics_preserve_discard_and_unknown_measurement() {
    for outcome in ["presented", "discarded", "unknown"] {
        let line = format!("hdr first_commit={outcome} luminance=unmeasured\n");
        let mut out = Vec::new();
        diagnostics(true, &mut line.as_bytes(), &mut out).unwrap();
        assert_eq!(out, line.as_bytes());
        assert!(crate::client::wait_line(&mut out.as_slice(), "mapped").is_err());
    }
}
