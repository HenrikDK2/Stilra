//! Matched colour-management workloads for both output renderers (port of bench_color.py).

use super::commit::{Hdr, commit_frames};
use super::{Ctx, Results};
use crate::common::Result;
use crate::icc_fixture::display_p3_profile;
use std::fs;
use std::path::PathBuf;

fn config(ctx: &Ctx) -> Result<PathBuf> {
    ctx.var("WM_BENCH_CONFIG")
        .map(PathBuf::from)
        .ok_or_else(|| "WM_BENCH_CONFIG is not set".to_owned())
}

fn io(error: std::io::Error) -> String {
    error.to_string()
}

fn measured(ctx: &mut Ctx, count: usize, hdr: Hdr, label: &str) -> Result<Results> {
    let (latency, cpu) = commit_frames(ctx, count, hdr, true)?;

    Ok(vec![
        (format!("{label} commit/frame"), latency),
        (format!("{label} CPU/frame"), vec![cpu.unwrap_or(0.0)]),
    ])
}

fn icc_rows(ctx: &mut Ctx, count: usize, hdr: bool) -> Result<Results> {
    let config = config(ctx)?;
    let profile = config.with_extension("icc");
    fs::write(&profile, display_p3_profile()).map_err(io)?;
    let text = format!("output {{\n icc = {}\n}}\n", profile.display());
    fs::write(&config, text).map_err(io)?;

    let (mode, label) = if hdr {
        (Hdr::Pq, "HDR ICC")
    } else {
        (Hdr::Off, "ICC")
    };

    measured(ctx, count, mode, label)
}

pub fn icc(ctx: &mut Ctx, count: usize) -> Result<Results> {
    icc_rows(ctx, count, false)
}

pub fn hdr_icc(ctx: &mut Ctx, count: usize) -> Result<Results> {
    icc_rows(ctx, count, true)
}

pub fn night_light(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let config = config(ctx)?;
    fs::write(config, "output {\n night-temperature = 4500\n}\n").map_err(io)?;

    measured(ctx, count, Hdr::Off, "Night light")
}

pub fn uncorrected_color(ctx: &mut Ctx, count: usize) -> Result<Results> {
    measured(ctx, count, Hdr::Off, "Uncorrected")
}
