//! bench-idle `workspace-roundtrip`: memory before, while shown and after a workspace trip.
//!
//! Owner observation (capture 20261209T181539): wm PSS grows ~100 -> ~200 MB after looking at
//! applications on another workspace once and stays there. Clients map while workspace 2 is shown
//! (wm-bench sets no app id, so no window rule can park them there), then workspace 1 returns.
//! Plain passes sample /proc only; the profiled pass dumps the memory snapshot per phase for the
//! per-surface holders (the dump itself leaves a profiler snapshot resident, so only the plain
//! passes feed the gated PSS). Renderers: `vulkan` and `software`. The dmabuf window needs
//! udmabuf; without it the scenario runs with the two SHM windows only.

use crate::client::Pipes;
use crate::common::Result;
use crate::common::json::Json;
use crate::idle_cases::py;
use crate::idle_probe::classes;
use crate::idle_profile::{dump, regions};
use crate::idle_report::mean;
use crate::idle_run::{Run, SIZE};
use crate::idle_scenarios::{CONFIG, SHM_SIZE, drain, tool, udmabuf_available};
use crate::session::Session;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

const PHASES: [&str; 3] = ["before", "shown", "after"];
const SETTLE: Duration = Duration::from_secs(2);
const SHOWN: Duration = Duration::from_secs(3);
const AFTER: Duration = Duration::from_secs(5);
pub const MODES: [&str; 2] = ["vulkan", "software"];
pub const HEADER: &str = concat!(
    "| scenario | PSS before | shown | after 5 s | growth | pixels PSS b/s/a | ",
    "parked after | texture after | growth ex texture |\n",
    "|---|---:|---:|---:|---:|---:|---:|---:|---:|"
);
const SHM_ENV: [(&str, &str); 4] = [
    ("WM_BENCH_SIZE", SHM_SIZE),
    ("WM_BENCH_BUFFER_SCALE", "2"),
    ("WM_BENCH_DAMAGE", "full"),
    ("WM_BENCH_CONTENT", "video"),
];

type Holders = Vec<(String, f64)>;

/// Region PSS plus the per-surface gauge holders of one phase dump.
struct Snapshot {
    regions: BTreeMap<String, f64>,
    holders: Holders,
}

impl Snapshot {
    /// MiB of the gauge holders whose name contains `word`.
    fn sum(&self, word: &str) -> f64 {
        self.holders
            .iter()
            .filter(|(name, _)| name.contains(word))
            .map(|(_, mib)| *mib)
            .fold(0.0, |a, b| a + b)
    }
}

fn snapshot(session: &Session, directory: &Path, phase: &str) -> Result<Snapshot> {
    let target = fs::canonicalize(directory)
        .map_err(|e| e.to_string())?
        .join(phase);
    dump(&session.path, "wm-test", &target)?;
    let text =
        fs::read_to_string(target.join("memory.snapshot.json")).map_err(|e| e.to_string())?;
    let data = Json::parse(&text)?;
    let holders = data
        .get("categories")
        .items()
        .iter()
        .filter(|row| row.get("bytes").as_f64().unwrap_or(0.0) != 0.0)
        .filter_map(|row| {
            let name = row
                .get("name")
                .as_str()
                .filter(|n| n.starts_with("memory:"))?;
            let mib = format!("{:.2}", row.get("bytes").as_f64()? / 1048576.0)
                .parse()
                .unwrap_or(0.0);

            Some((name.to_owned(), mib))
        })
        .collect();

    Ok(Snapshot {
        regions: regions(&target)?,
        holders,
    })
}

/// Two scale-2 SHM windows and, where udmabuf exists, one dmabuf window.
fn clients(session: &mut Session, bin: &Path) -> Result<Vec<crate::client::Proc>> {
    let mut started = Vec::new();

    for _ in 0..2 {
        let mut client = tool(
            session,
            bin,
            &["surface", "step"],
            &SHM_ENV,
            Pipes {
                stdin: true,
                stdout: true,
                stderr: false,
            },
        )?;
        client.wait_stdout("shown")?;
        started.push(client);
    }

    if udmabuf_available() {
        let env = [
            ("WM_BENCH_SIZE", "1280x720"),
            ("WM_BENCH_BUFFER", "udmabuf"),
        ];
        let mut client = tool(
            session,
            bin,
            &["surface", "still"],
            &env,
            Pipes {
                stdin: false,
                stdout: true,
                stderr: false,
            },
        )?;
        drain(client.stdout.take().ok_or("still stdout")?);
        started.push(client);
    }

    Ok(started)
}

/// Samples keyed `<metric>_<phase>`: wm PSS, `pixels` PSS and, if `directory`, snapshots.
fn measure(bin: &Path, renderer: &str, directory: Option<&Path>) -> Result<(Run, Vec<Snapshot>)> {
    let args = ["--size", SIZE, "--renderer", renderer, "--refresh", "120"];
    let mut env = vec![("WM_VK_RENDER_NODE", "0".to_owned())];

    if let Some(directory) = directory {
        fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        env.push((
            "WM_PROFILE",
            fs::canonicalize(directory)
                .map_err(|e| e.to_string())?
                .display()
                .to_string(),
        ));
        env.push(("STILRA_PROFILE", "1".into()));
    }

    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut session = Session::start(bin, &args, &env, Some(CONFIG))?;
    let mut keys = session.bench_tool(
        &["stream"],
        Pipes {
            stdin: true,
            stdout: true,
            stderr: false,
        },
    )?;
    keys.wait_stdout("ready")?;
    let (pid, mut run, mut snapshots) = (session.wm_pid, Run::default(), Vec::new());
    let mut sample = |session: &Session, phase: &str, run: &mut Run| -> Result<()> {
        let memory = classes(pid)?;
        run.metrics.insert(format!("pss_{phase}"), memory["pss"]);
        run.metrics.insert(
            format!("pixels_{phase}"),
            memory.get("pixels").copied().unwrap_or(0.0),
        );

        if let Some(directory) = directory {
            snapshots.push(snapshot(session, directory, phase)?);
        }

        Ok(())
    };

    std::thread::sleep(SETTLE);
    sample(&session, "before", &mut run)?;
    keys.send("Super+2\n")?;
    let held = clients(&mut session, bin)?;
    std::thread::sleep(SHOWN);
    sample(&session, "shown", &mut run)?;
    keys.send("Super+1\n")?;
    std::thread::sleep(AFTER);
    sample(&session, "after", &mut run)?;
    drop(held);
    session.finish()?;
    run.metrics.insert(
        "pss_shown_growth".into(),
        run.metrics["pss_shown"] - run.metrics["pss_before"],
    );
    run.metrics.insert(
        "pss_growth".into(),
        run.metrics["pss_after"] - run.metrics["pss_before"],
    );

    Ok((run, snapshots))
}

/// `runs` plain passes plus one profiled pass; the kernel drops anon VMA names here, so `pixels`
/// and the holder sums of every pass come from the profiled region table.
pub fn run(
    bin: &Path,
    renderer: &str,
    runs: usize,
    _window: f64,
    directory: &Path,
) -> Result<(Vec<Run>, Run)> {
    let mut plain = (0..runs)
        .map(|_| measure(bin, renderer, None).map(|(run, _)| run))
        .collect::<Result<Vec<Run>>>()?;
    let (mut profiled, snapshots) = measure(bin, renderer, Some(directory))?;

    for row in &mut plain {
        for (phase, snap) in PHASES.iter().zip(&snapshots) {
            row.metrics
                .insert(format!("pixels_{phase}"), snap.regions["pixels"]);
            row.metrics
                .insert(format!("parked_{phase}"), snap.sum("parked unscaled"));
            row.metrics
                .insert(format!("copies_{phase}"), snap.sum("pixel copy"));
            row.metrics.insert(
                format!("texture_{phase}"),
                snap.sum("Surface Vulkan texture"),
            );
        }

        // lavapipe keeps texture memory in the wm's own heap (VRAM on a real GPU), so the gated
        // growth excludes the textures' change; `pss_growth` stays as measured.
        let growth = row.metrics["texture_after"] - row.metrics["texture_before"];
        row.metrics.insert(
            "pss_growth_ex_texture".into(),
            row.metrics["pss_growth"] - growth,
        );
    }

    // Per-phase holders of the profiled pass; profiler-own rows are labelled, not growth.
    for (phase, snap) in PHASES.iter().zip(&snapshots) {
        let own: f64 = snap
            .holders
            .iter()
            .filter(|(n, _)| n.contains("Profiler") && !n.contains("reserved"))
            .map(|(_, m)| *m)
            .fold(0.0, |a, b| a + b);
        let held: Vec<String> = snap
            .holders
            .iter()
            .filter(|(n, _)| !n.contains("Profiler") && !n.contains("budget"))
            .map(|(n, m)| format!("{} {}", n.trim_start_matches("memory:"), py(*m, 2)))
            .collect();
        profiled.notes.push(format!(
            "holders {phase}: {}; profiler-own resident {own:.2}",
            held.join(", ")
        ));
    }

    Ok((plain, profiled))
}

/// One line: wm PSS before / shown / after, growth, `pixels` PSS and parked pixels after.
pub fn table(label: &str, rows: &[Run]) -> String {
    let pss: Vec<String> = PHASES
        .iter()
        .map(|p| format!("{:.1}", mean(rows, &format!("pss_{p}"))))
        .collect();
    let pixels: Vec<String> = PHASES
        .iter()
        .map(|p| format!("{:.1}", mean(rows, &format!("pixels_{p}"))))
        .collect();

    format!(
        "| {label} | {} | {:.1} | {} | {:.1} | {:.1} | {:.1} |",
        pss.join(" | "),
        mean(rows, "pss_growth"),
        pixels.join("/"),
        mean(rows, "parked_after"),
        mean(rows, "texture_after"),
        mean(rows, "pss_growth_ex_texture")
    )
}

pub fn evidence(label: &str, profiled: &Run) -> Vec<String> {
    profiled
        .notes
        .iter()
        .map(|note| format!("  {label} {note}"))
        .collect()
}
