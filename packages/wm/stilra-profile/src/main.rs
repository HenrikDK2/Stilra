//! `stilra-profile`: record, analyze and compare Stilra desktop profiles.

mod ab;
mod analysis;
mod attribution;
mod bundle;
mod cli;
mod commit_report;
mod diag_stats;
mod diagnostics;
mod drm;
mod episodes;
#[cfg(test)]
mod evaluate;
mod events;
mod evidence;
mod extras;
mod flows;
mod frame_misses;
mod glance;
mod gpu_clients;
mod gpu_jobs;
mod gpu_state;
mod host;
mod idle_budget;
mod idle_dispatch;
mod idle_motion;
mod idle_symbols;
mod input_split;
use stilra_json as json;
use stilra_json::{list, obj};
mod memory;
mod memory_components;
mod memory_diagnostics;
mod memory_tree;
mod metadata;
use stilra_json::num;
mod pacing;
mod perf;
mod perf_symbols;
mod proc;
mod py;
mod record;
mod repaint;
mod report;
mod resources;
mod rolling;
mod rule_text;
mod rules;
mod rules_global;
mod sandbox;
mod services;
mod session;
mod session_segments;
mod sha256;
mod spanmap;
mod stack_windows;
mod stacks;
mod surface_report;
mod tally;
mod trace;
mod trace_counters;
mod work;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match cli::run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("stilra-profile: {error}");
            ExitCode::from(1)
        }
    }
}
