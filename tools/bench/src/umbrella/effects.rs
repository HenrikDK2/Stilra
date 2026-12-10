//! Full-output redraw over wallpaper in private headless sessions (port of bench-effects).

use super::effects_opts::Selection;
use super::effects_run::{Options, measure};
use super::flow::Deadline;
use crate::common::Result;
use crate::common::json::Json;
use crate::slot;
use crate::stage::runner::tempdir;
use std::fs;
use std::path::Path;

pub const OUTPUT_SIZES: [&str; 2] = ["1920x1080", "5120x1440"];
pub const MODE_OFF: &str = "off";
pub const MODE_REDRAW: &str = "redraw";
pub const MODE_ANIMATE: &str = "animate";
pub const MODE_VEIL: &str = "veil";
pub const WARMUP_FRAMES: usize = 5;
const RANKING_RUNS: usize = 3;
const SCENARIO_ALARM: u64 = 120;

fn modes_to_run(options: &Options) -> Vec<&'static str> {
    match options.selection {
        Selection::Veil => vec![MODE_OFF, MODE_VEIL],
        Selection::Ranking => vec![MODE_REDRAW, MODE_ANIMATE],
        Selection::Baseline => vec![MODE_OFF],
        Selection::Animate => vec![MODE_ANIMATE],
        Selection::All => vec![MODE_OFF, MODE_REDRAW, MODE_ANIMATE],
    }
}

/// Run the selected rows, handing each finished row to `emit`.
pub fn rows(binary: &Path, options: &Options, emit: &mut dyn FnMut(Json)) -> Result<()> {
    let binary = binary
        .canonicalize()
        .map_err(|e| format!("{}: {e}", binary.display()))?;
    let runs = if options.ranking() { RANKING_RUNS } else { 1 };

    let sizes: Vec<&str> = match &options.size {
        Some(size) => vec![size.as_str()],
        None => OUTPUT_SIZES.to_vec(),
    };

    for size in sizes {
        let slides = tempdir("wm-bench-slides")?;
        let outcome = modes_to_run(options).into_iter().try_for_each(|mode| {
            (1..=runs).try_for_each(|run| {
                let _deadline = Deadline::arm(SCENARIO_ALARM, "headless benchmark");

                emit(measure(&binary, options, size, mode, run, &slides)?);

                Ok::<(), String>(())
            })
        });
        let _ = fs::remove_dir_all(&slides);
        outcome?;
    }

    Ok(())
}

/// The ranking rows of the fixed effects config, as the report consumes them.
pub fn ranking_rows(binary: &Path) -> Result<Vec<Json>> {
    let options = Options {
        selection: Selection::Ranking,
        ..Options::default()
    };

    let mut collected = Vec::new();
    rows(binary, &options, &mut |row| collected.push(row))?;

    Ok(collected)
}

/// `bench-effects BIN_DIR [--frost N] [--ranking] [--renderer R] [--baseline] [--animate]
/// [--veil] [--smoke] [--size S] [--frames N]`.
pub fn run(binary: &Path, args: &[String]) -> Result<()> {
    let options = Options::parse(args)?;
    slot::claim()?;

    rows(binary, &options, &mut |row| println!("{}", row.write()))
}
