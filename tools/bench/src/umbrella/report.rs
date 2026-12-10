//! Assemble and publish the desktop benchmark report (port of bench_report.py).

use super::deps::{desktop_rows, write_cost_ranking};
use super::latency::{BenchRunner, LatencyRun, drag_runs, idle_and_load_runs};
use super::markdown::{self, show};
use super::{effects, gpu};
use crate::common::Result;
use crate::common::json::Json;
use crate::stage::build::Snapshot;
use crate::stage::report::{hostname_hash, now_iso, pretty};
use std::fs;
use std::path::{Path, PathBuf};

const BENCHMARK_DIRECTORY: &str = "docs/performance/benchmarks";
const DEFAULT_SIZE: &str = "1920x1080";

fn today() -> String {
    now_iso()[..10].to_owned()
}

/// Name the content overrides, for example `launch-synthetic-blank`.
pub fn workload_tag(workload: &Json) -> String {
    let mut fields: Vec<&(String, Json)> = workload.fields().iter().collect();
    fields.sort_by(|a, b| a.0.cmp(&b.0));

    fields
        .iter()
        .map(|(key, value)| {
            let name = key.strip_prefix("WM_BENCH_").unwrap_or(key).to_lowercase();

            format!("{name}-{}", show(value))
        })
        .collect::<Vec<_>>()
        .join("-")
}

fn title(quick: bool, day: &str, host: &str) -> String {
    let kind = if quick { "quick check" } else { "baseline" };

    format!("# wm Phase 1 {kind} · {day} · {host}")
}

/// Report sections from the title through the fixed effects table.
pub fn collect_sections(
    quick: bool,
    size: &str,
    revision: &str,
    runs: &[LatencyRun],
    resources: &Json,
    desktop: &[Json],
) -> Result<Vec<String>> {
    let head = [
        title(quick, &today(), &hostname_hash()),
        super::machine::machine_summary(size, revision)?,
    ];

    assemble(head, runs, resources, desktop)
}

/// The sections after the title and machine summary are fixed by the measured data.
pub(super) fn assemble(
    [title, machine]: [String; 2],
    runs: &[LatencyRun],
    resources: &Json,
    desktop: &[Json],
) -> Result<Vec<String>> {
    let effect_rows: Vec<&Json> = desktop
        .iter()
        .filter(|row| row.fields().iter().any(|(key, _)| key == "cold_max"))
        .collect();
    let mut sections = vec![title, markdown::TIMING_WARNING.to_owned(), machine];
    sections.extend(markdown::latency_section(runs)?);
    sections.extend(markdown::noise_section(runs)?);
    sections.extend(markdown::motion_cpu_lines(runs));
    sections.extend(markdown::resources_section(resources)?);
    sections.extend(markdown::effects_section(&effect_rows)?);

    Ok(sections)
}

fn file_name(day: &str, host: &str, size: &str, quick: bool, workload: &Json) -> String {
    let quick = if quick { "-quick" } else { "" };
    let mut name = format!("{day}-{host}-{size}-desktop{quick}");

    if !workload.fields().is_empty() {
        name.push('-');
        name.push_str(&workload_tag(workload));
    }

    format!("{name}.md")
}

pub fn destination(quick: bool, size: &str, workload: &Json) -> PathBuf {
    let name = file_name(&today(), &hostname_hash(), size, quick, workload);

    Path::new(BENCHMARK_DIRECTORY).join(name)
}

fn ranking_path(dest: &Path, quick: bool, workload: &Json) -> PathBuf {
    if quick || !workload.fields().is_empty() {
        let stem = dest
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into());

        return dest.with_file_name(format!("{stem}-ranking.md"));
    }

    dest.with_file_name("cost-ranking.md")
}

fn replace(scratch: &Path, target: &Path, text: &str) -> Result<()> {
    fs::write(scratch, text).map_err(|e| format!("{}: {e}", scratch.display()))?;
    fs::rename(scratch, target).map_err(|e| format!("{}: {e}", target.display()))
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into())
}

/// Everything `publish` writes next to the Markdown.
pub struct Run<'a> {
    pub quick: bool,
    pub size: &'a str,
    pub snapshot: &'a Snapshot,
    pub runs: &'a [LatencyRun],
    pub resources: &'a Json,
    pub desktop: Vec<Json>,
    pub competitors: bool,
}

/// Write the machine-readable JSON, cost ranking and Markdown atomically.
pub fn publish(run: &Run, mut sections: Vec<String>) -> Result<()> {
    let workload = run.resources.get("content_overrides");
    let dest = destination(run.quick, run.size, workload);
    fs::create_dir_all(dest.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;

    if !workload.fields().is_empty() {
        sections.insert(1, format!("Workload: {}", workload_tag(workload)));
    }

    let machine = dest.with_extension("json");
    let scratch = dest.with_extension("tmp");
    let hashes = run.snapshot.binary_hashes()?;
    let latency: Vec<(String, Json)> = run
        .runs
        .iter()
        .map(|item| (item.name.clone(), item.result.clone()))
        .collect();
    let data = Json::Obj(vec![
        (
            "binaries_sha256".into(),
            Json::Obj(hashes.into_iter().map(|(k, v)| (k, Json::Str(v))).collect()),
        ),
        ("resources".into(), run.resources.clone()),
        ("latency".into(), Json::Obj(latency)),
        ("desktop".into(), Json::Arr(run.desktop.clone())),
        ("desktop_hdr".into(), Json::Bool(true)),
        ("desktop_scaled".into(), Json::Bool(true)),
        ("content".into(), workload.clone()),
    ]);
    replace(&scratch, &machine, &(pretty(&data) + "\n"))?;

    let ranking = ranking_path(&dest, run.quick, workload);
    let label = std::env::var("WM_BENCH_LABEL").unwrap_or_else(|_| "Desktop benchmark".into());
    write_cost_ranking(&machine, &ranking, &label, run.competitors)?;
    sections.push(format!(
        "[Desktop operation percentiles, weighted costs and p99 spread]({})",
        name_of(&ranking)
    ));
    sections.push(format!(
        "[Machine-readable results and measured binary hashes]({})",
        name_of(&machine)
    ));
    replace(&scratch, &dest, &(sections.join("\n\n") + "\n"))?;
    println!("{}", dest.display());

    Ok(())
}

/// Run every benchmark and publish the report.
pub fn report(quick: bool, out: &Path, snapshot: &Snapshot, competitors: bool) -> Result<()> {
    let size = std::env::var("WM_BENCH_SIZE").unwrap_or_else(|_| DEFAULT_SIZE.into());
    let revision = snapshot.revision();
    let exe = snapshot.wm_bench();

    if quick && std::env::var("WM_BENCH_RENDERER").is_ok_and(|r| !r.is_empty()) {
        return gpu::run(&exe);
    }

    let runner = BenchRunner::new(&exe, out, &size);

    if quick {
        super::output_color_load::idle(&snapshot.directory)?;
    }

    let resources = runner.run(&["resources"], false)?;
    let mut runs = idle_and_load_runs(&runner, quick, resources.get("content_overrides"))?;
    let (grabs, stock_drag_rows) = drag_runs(&runner, quick)?;
    runs.extend(grabs);
    let mut desktop = desktop_rows(&exe, quick, &[])?;
    desktop.extend(stock_drag_rows);
    desktop.extend(effects::ranking_rows(&snapshot.directory)?);
    let sections = collect_sections(quick, &size, &revision, &runs, &resources, &desktop)?;
    let run = Run {
        quick,
        size: &size,
        snapshot,
        runs: &runs,
        resources: &resources,
        desktop,
        competitors,
    };

    publish(&run, sections)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workload(pairs: &[(&str, &str)]) -> Json {
        Json::Obj(
            pairs
                .iter()
                .map(|(k, v)| ((*k).into(), Json::Str((*v).into())))
                .collect(),
        )
    }

    #[test]
    fn tag_sorts_keys_and_drops_prefix() {
        let tag = workload_tag(&workload(&[
            ("WM_BENCH_LAUNCH", "synthetic-blank"),
            ("A_KEY", "1"),
        ]));

        assert_eq!(tag, "a_key-1-launch-synthetic-blank");
    }

    #[test]
    fn names_follow_mode_and_workload() {
        let none = workload(&[]);
        let blank = workload(&[("WM_BENCH_LAUNCH", "synthetic-blank")]);

        assert_eq!(
            file_name("2026-12-10", "ab12cd34", "1920x1080", false, &none),
            "2026-12-10-ab12cd34-1920x1080-desktop.md"
        );
        assert_eq!(
            file_name("2026-12-10", "ab12cd34", "5120x1440", true, &blank),
            "2026-12-10-ab12cd34-5120x1440-desktop-quick-launch-synthetic-blank.md"
        );
    }

    #[test]
    fn ranking_is_shared_only_for_the_plain_full_report() {
        let dest = Path::new("d/2026-x-desktop.md");
        let blank = workload(&[("WM_BENCH_LAUNCH", "x")]);

        assert_eq!(
            ranking_path(dest, false, &workload(&[])),
            Path::new("d/cost-ranking.md")
        );
        assert_eq!(
            ranking_path(dest, true, &workload(&[])),
            Path::new("d/2026-x-desktop-ranking.md")
        );
        assert_eq!(
            ranking_path(dest, false, &blank),
            Path::new("d/2026-x-desktop-ranking.md")
        );
    }

    #[test]
    fn title_marks_the_quick_check() {
        assert_eq!(
            title(true, "2026-12-10", "h"),
            "# wm Phase 1 quick check · 2026-12-10 · h"
        );
        assert_eq!(title(false, "d", "h"), "# wm Phase 1 baseline · d · h");
    }
}
