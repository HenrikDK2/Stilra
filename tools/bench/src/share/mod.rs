//! `share-real`: wm-portal screen sharing against real PipeWire.
//!
//! Usage: share-real RELEASE_DIR
//!
//! Per output size (1920x1080, 5120x1440) builds the private stack of [`sandbox::Sandbox`],
//! opens a ScreenCast session through the real xdg-desktop-portal like an app would, and checks
//! real libpipewire consumers: gst-launch-1.0 pipewiresrc (caps, buffers flow) and
//! consumer.c (size, format, crop, damage, pixels against wm's frame dump).
//! Not part of `just check`: it needs daemons. The portal client itself is
//! `wm-bench portal` (stilra-bench links no workspace crate).

mod checks;
mod consumer;
mod environment;
mod inspect;
mod lines;
mod sandbox;
#[cfg(test)]
mod tests;

use crate::common::Result;
use sandbox::Sandbox;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const SIZES: [&str; 2] = ["1920x1080", "5120x1440"];
const PICK: &str = "0 output:WM-1";
const DMABUF_CONFIG: &str = "app * {\n    share-dmabuf = yes\n}\n";

pub fn run(args: &[String]) -> ExitCode {
    match main(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("share-real: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse_size(size: &str) -> Result<(u32, u32)> {
    let (width, height) = size
        .split_once('x')
        .ok_or_else(|| format!("bad size {size}"))?;
    let number = |text: &str| text.parse().map_err(|_| format!("bad size {size}"));

    Ok((number(width)?, number(height)?))
}

/// DmaBuf needs a usable /dev/udmabuf; without it wm offers MemFd only.
fn udmabuf() -> bool {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/udmabuf")
        .is_ok()
}

fn main(args: &[String]) -> Result<()> {
    let [release] = args else {
        return Err("usage: share-real RELEASE_DIR".into());
    };

    let bin = std::fs::canonicalize(release).map_err(|e| format!("{release}: {e}"))?;
    let binary = consumer::build(&bin)?;
    let usable = udmabuf();

    for size in SIZES {
        checked(&bin, &binary, size, false)?;

        if usable {
            checked(&bin, &binary, size, true)?;
        }
    }

    if !usable {
        println!("share-dmabuf NOT TESTED: /dev/udmabuf not usable, wm offers MemFd (SHM) only");
    }

    println!("share-real ok");

    Ok(())
}

/// Checks one size: MemFd, or the share-dmabuf app with a DmaBuf consumer.
fn checked(bin: &Path, binary: &Path, size: &str, dmabuf: bool) -> Result<()> {
    let output = parse_size(size)?;
    let config = dmabuf.then_some(DMABUF_CONFIG);
    let mut sandbox = Sandbox::start(bin, size, PICK, config, "software")?;
    let result = (|| {
        let label = if dmabuf { " share-dmabuf" } else { "" };
        println!("{size}{label}: sandbox {}", sandbox.root.display());

        if !dmabuf {
            checks::gstreamer(&mut sandbox, output)?;
        }

        checks::consumer(&mut sandbox, binary, output, dmabuf)
    })();

    if result.is_err() {
        sandbox.log_tails();
        let logs: PathBuf = bin.parent().ok_or("no parent")?.join("share-real/logs");
        sandbox.save_logs(&logs)?;
    }

    result
}
