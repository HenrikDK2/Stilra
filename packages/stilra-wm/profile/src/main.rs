//! `stilra-profile`: record and analyze Stilra desktop profiles.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

mod bundle;
mod cli;
#[cfg(test)]
mod evaluate;
mod record;
mod rolling;
mod sandbox;
mod workload;

use profile_base::{files, host, py};
#[cfg(test)]
use profile_frames::{episodes, rule_text, spanmap};
#[cfg(test)]
use profile_gpu::surface_report;
use profile_proc::{gpu_state, metadata, proc, session};
use profile_report_cli::{report, scores};
use profile_symbols::{diagnostics, perf};
use profile_trace::session_segments;
use stilra_json as json;
#[cfg(test)]
use stilra_json::list;
use stilra_json::obj;

use std::process::ExitCode;

fn main() -> ExitCode {
    let _logs = stilra_log::init_warnings("profile");
    let args: Vec<String> = std::env::args().skip(1).collect();

    match cli::run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("stilra-profile: {error}");
            ExitCode::from(1)
        }
    }
}
