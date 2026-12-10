//! `share-real`: wm-portal screen sharing against real PipeWire (port of scripts/bench/share-real).
//!
//! Usage: share-real RELEASE_DIR [--bench] | RELEASE_DIR --suite SIZE RENDERER COUNT
//!
//! Per output size (1920x1080, 5120x1440) builds the private stack of [`sandbox::Sandbox`],
//! opens a ScreenCast session through the real xdg-desktop-portal like an app would, and checks
//! real libpipewire consumers: gst-launch-1.0 pipewiresrc (caps, buffers flow) and
//! share_real_consumer.c (size, format, crop, damage, pixels against wm's frame dump).
//! `--bench` adds compose->consumer wake latency and wm-portal CPU per frame with continuous
//! full-damage and typing content. `--suite` prints the native-size rows of the `capture` bench
//! area as JSON lines. Not part of `just check`: it needs daemons. The portal client itself is
//! `wm-bench portal` (stilra-bench links no workspace crate).

mod checks;
mod consumer;
mod environment;
mod inspect;
mod measure;
mod sandbox;
#[cfg(test)]
mod tests;

use crate::common::Result;
use measure::{CONTENT, FRAMES, Measured, Stream, percentile};
use sandbox::Sandbox;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const SIZES: [&str; 2] = ["1920x1080", "5120x1440"];
const PICK: &str = "0 output:WM-1";
const DMABUF_CONFIG: &str = "app * {\n    share-dmabuf = yes\n}\n";

type Row = (String, String, &'static str, Measured);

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

fn memory(dmabuf: bool) -> &'static str {
    if dmabuf { "DmaBuf" } else { "MemFd" }
}

fn main(args: &[String]) -> Result<()> {
    let Some(release) = args.first() else {
        return Err("usage: share-real RELEASE_DIR [--bench | --suite SIZE RENDERER COUNT]".into());
    };

    let bin = std::fs::canonicalize(release).map_err(|e| format!("{release}: {e}"))?;

    if args.get(1).map(String::as_str) == Some("--suite") {
        let [size, renderer, count] = &args[2..] else {
            return Err("--suite takes SIZE RENDERER COUNT".into());
        };

        let count = count.parse().map_err(|_| format!("bad count {count}"))?;

        return suite(&bin, size, renderer, count);
    }

    let with_bench = args.iter().any(|arg| arg == "--bench");
    let binary = consumer::build(&bin)?;
    let mut rows = Vec::new();
    let usable = udmabuf();

    for size in SIZES {
        rows.extend(checked(&bin, &binary, size, with_bench, false)?);

        if usable {
            rows.extend(checked(&bin, &binary, size, with_bench, true)?);
        }
    }

    if !usable {
        println!("share-dmabuf skipped: /dev/udmabuf not usable");
    }

    println!("share-real ok");
    table(&rows);

    Ok(())
}

/// Native-size bench rows of the `capture` area, one JSON line each.
fn suite(bin: &Path, size: &str, renderer: &str, count: usize) -> Result<()> {
    let output = parse_size(size)?;
    let mut binary = bin.parent().ok_or("no parent")?.join("share-real/consumer");

    if !binary.exists() {
        binary = consumer::build(bin)?;
    }

    let mut memories = vec![false];

    if udmabuf() {
        memories.push(true);
    }

    for dmabuf in memories {
        let config = dmabuf.then_some(DMABUF_CONFIG);
        let pick = format!("{PICK} size=native");
        let mut sandbox = Sandbox::start(bin, size, &pick, config, renderer)?;
        let stream = Stream {
            binary: &binary,
            output,
            dmabuf,
        };

        for (content, _) in CONTENT {
            let row = measure::bench(&mut sandbox, &stream, content, count, true)?;
            let operation = format!("Commit to PipeWire ({content}, {})", memory(dmabuf));
            println!("{}", row.row(&operation).write());
        }
    }

    Ok(())
}

/// Checks one size (MemFd, or the share-dmabuf app with a DmaBuf consumer), then benches it.
fn checked(
    bin: &Path,
    binary: &Path,
    size: &str,
    with_bench: bool,
    dmabuf: bool,
) -> Result<Vec<Row>> {
    let output = parse_size(size)?;
    let config = dmabuf.then_some(DMABUF_CONFIG);
    let mut sandbox = Sandbox::start(bin, size, PICK, config, "software")?;
    let result = (|| {
        let label = if dmabuf { " share-dmabuf" } else { "" };
        println!("{size}{label}: sandbox {}", sandbox.root.display());

        if !dmabuf {
            checks::gstreamer(&mut sandbox, output)?;
        }

        checks::consumer(&mut sandbox, binary, output, dmabuf)?;
        let mut rows = Vec::new();

        if with_bench {
            let stream = Stream {
                binary,
                output,
                dmabuf,
            };

            for (content, _) in CONTENT {
                let row = measure::bench(&mut sandbox, &stream, content, FRAMES, false)?;
                rows.push((size.to_owned(), content.to_owned(), memory(dmabuf), row));
            }
        }

        Ok(rows)
    })();

    if result.is_err() {
        sandbox.log_tails();
        let logs: PathBuf = bin.parent().ok_or("no parent")?.join("share-real/logs");
        sandbox.save_logs(&logs)?;
    }

    result
}

fn table(rows: &[Row]) {
    if rows.is_empty() {
        return;
    }

    println!(
        "\n| Output | Content | Memory | Frames | Repeated pts | Damage % \
         | Compose->consumer p50 µs | p99 µs | Portal CPU µs/frame |"
    );
    println!("| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |");

    for (size, content, memory, row) in rows {
        println!(
            "| {size} | {content} | {memory} | {} | {} | {:.1} | {:.0} | {:.0} | {:.1} |",
            row.hop.len(),
            row.repeats,
            row.damage * 100.0,
            percentile(&row.hop, 50),
            percentile(&row.hop, 99),
            row.cpu
        );
    }
}
