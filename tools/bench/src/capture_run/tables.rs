//! The table drivers of bench-capture: each prints its rows as they are measured.

use super::client::{CONTENTS, SIZES, SOURCES};
use super::copies::{Copies, copies, cursor_only, display, hdr, idle, rotated_copies};
use super::portal::{PortalCopies, portal_copies, portal_idle, share_compose};
use super::summary::{
    PortalCase, RotatedCase, copy_row, cursor_only_row, hdr_row, idle_row, output_header,
    per_output_line, portal_row, portal_window_row, ring_line, rotated_line, stats, toggle_row,
};

use crate::common::Result;
use crate::umbrella::flow::Deadline;
use std::path::Path;
use std::process::Command;

/// Frame budget of a run.
#[derive(Clone, Copy)]
pub struct Plan {
    pub frames: usize,
    pub pairs: usize,
}

/// Buffer kinds of the run: udmabuf ones only when the device is usable, then the selection.
pub fn buffers(selected: &[String]) -> Vec<&'static str> {
    let mut kinds = vec!["shm", "sealed", "wlr-shm", "wlr-sealed"];

    if std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/udmabuf")
        .is_ok()
    {
        kinds.extend(["dmabuf", "wlr-dmabuf"]);
    }

    if selected.is_empty() {
        return kinds;
    }

    kinds
        .into_iter()
        .filter(|kind| selected.iter().any(|name| name == kind))
        .collect()
}

pub fn rotated_table(bin: &Path, plan: Plan, kinds: &[&str]) -> Result<()> {
    for size in SIZES {
        for kind in kinds {
            for pair in 0..plan.pairs {
                let order = if pair % 2 == 1 {
                    [Some(*kind), None]
                } else {
                    [None, Some(*kind)]
                };

                for capture in order {
                    let _deadline = Deadline::arm(120, "rotated capture benchmark");
                    let rows = rotated_copies(bin, size, capture, plan.frames)?;
                    let case = RotatedCase {
                        size,
                        kind,
                        pair,
                        capture: capture.is_some(),
                    };

                    for (label, times) in rows.iter().filter(|(_, times)| !times.is_empty()) {
                        println!("{}", rotated_line(label, &case, &stats(times)?));
                    }
                }
            }
        }
    }

    Ok(())
}

pub fn ring_table(bin: &Path, plan: Plan) -> Result<()> {
    for size in SIZES {
        for pair in 0..plan.pairs {
            let order = if pair % 2 == 1 {
                [true, false]
            } else {
                [false, true]
            };

            for border in order {
                let _deadline = Deadline::arm(120, "capture ring benchmark");
                let row = stats(&share_compose(bin, size, true, plan.frames, Some(border))?)?;
                println!("{}", ring_line(size, pair, border, &row));
            }
        }
    }

    Ok(())
}

pub fn gpu_rows(bin: &Path, frames: usize) -> Result<()> {
    for kind in ["sealed", "wlr-sealed"] {
        let _deadline = Deadline::arm(120, "capture benchmark");
        let case = Copies {
            size: "1920x1080",
            content: "window",
            kind,
            source: "output",
            vulkan: true,
            per_output: false,
        };

        let row = stats(&copies(bin, &case, frames)?)?;
        println!("Vulkan 1920x1080 {kind} copy p50 {:.0} µs", row.p50);
    }

    Ok(())
}

pub fn per_output_rows(bin: &Path, frames: usize) -> Result<()> {
    for size in SIZES {
        for kind in ["shm", "wlr-shm"] {
            let _deadline = Deadline::arm(120, "capture benchmark");
            let case = Copies {
                size,
                content: "window",
                kind,
                source: "output",
                vulkan: false,
                per_output: true,
            };

            let row = stats(&copies(bin, &case, frames)?)?;
            println!("{}", per_output_line(size, kind, &row));
        }
    }

    Ok(())
}

pub fn hdr_table(bin: &Path, frames: usize) -> Result<()> {
    println!("\n| Output | HDR surface path | Compose p50 µs | p99 µs | Frame p50 µs | p99 µs |");
    println!("| --- | --- | ---: | ---: | ---: | ---: |");

    for size in SIZES {
        for captured in [false, true] {
            let _deadline = Deadline::arm(120, "capture benchmark");
            let (compose, frame) = hdr(bin, size, captured, frames)?;
            println!(
                "{}",
                hdr_row(size, captured, &stats(&compose)?, &stats(&frame)?)
            );
        }
    }

    Ok(())
}

pub fn portal_window_table(bin: &Path, frames: usize) -> Result<()> {
    println!(
        "| Output | Portal window | Copy p50 µs | Copy p99 µs | Worker p50 µs | Worker p99 µs |"
    );
    println!("| --- | --- | ---: | ---: | ---: | ---: |");

    for size in SIZES {
        for content in ["full", "typing"] {
            let _deadline = Deadline::arm(120, "portal window benchmark");
            let case = PortalCopies {
                size,
                content,
                stream: "native",
                embedded: false,
                window: true,
            };

            let (copy, worker) = portal_copies(bin, &case, frames)?;
            println!(
                "{}",
                portal_window_row(size, content, &stats(&copy)?, &stats(&worker)?)
            );
        }
    }

    Ok(())
}

/// The default report: every table in order, ending with the portal stream cost test.
pub fn default_tables(bin: &Path, plan: Plan, kinds: &[&str]) -> Result<()> {
    let frames = plan.frames;
    println!("{}\n{}", output_header()[0], output_header()[1]);

    for size in SIZES {
        for source in SOURCES {
            for content in CONTENTS {
                // wlr-screencopy has no toplevel source.
                for kind in kinds
                    .iter()
                    .filter(|k| source == "output" || !k.contains("wlr"))
                {
                    let _deadline = Deadline::arm(120, "capture benchmark");
                    let case = Copies {
                        size,
                        content,
                        kind,
                        source,
                        vulkan: false,
                        per_output: false,
                    };

                    let row = stats(&copies(bin, &case, frames)?)?;
                    println!("{}", copy_row(size, source, content, kind, &row));
                }
            }
        }
    }

    println!(
        "\n| Output | Window capture | Compose p50 µs | p99 µs |\n| --- | --- | ---: | ---: |"
    );

    for size in SIZES {
        for captured in [false, true] {
            let _deadline = Deadline::arm(120, "capture benchmark");
            let row = stats(&display(bin, size, captured, frames)?)?;
            println!("{}", toggle_row(size, captured, &row));
        }
    }

    println!("\n| Output | Output share | Compose p50 µs | p99 µs |\n| --- | --- | ---: | ---: |");

    for size in SIZES {
        for shared in [false, true] {
            let _deadline = Deadline::arm(120, "capture benchmark");
            let row = stats(&share_compose(bin, size, shared, frames, None)?)?;
            println!("{}", toggle_row(size, shared, &row));
        }
    }

    portal_rows(bin, frames)?;
    portal_window_table(bin, frames)?;
    hdr_table(bin, frames)?;
    cursor_rows(bin, frames)?;
    idle_rows(bin)?;

    portal_stream_cost()
}

fn portal_rows(bin: &Path, frames: usize) -> Result<()> {
    println!(
        "\n| Output | Content | Portal stream | Cursor | Copy p50 µs | p99 µs | \
         max µs | Worker p50 µs | p99 µs |"
    );
    println!("| --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: |");

    for size in SIZES {
        for content in ["full", "typing"] {
            for (stream, embedded) in [("native", false), ("half", false), ("half", true)] {
                let _deadline = Deadline::arm(120, "capture benchmark");
                let run = PortalCopies {
                    size,
                    content,
                    stream,
                    embedded,
                    window: false,
                };

                let (copy, worker) = portal_copies(bin, &run, frames)?;
                let case = PortalCase {
                    size,
                    content,
                    stream,
                    embedded,
                };

                println!("{}", portal_row(&case, &stats(&copy)?, &stats(&worker)?));
            }
        }
    }

    Ok(())
}

fn cursor_rows(bin: &Path, frames: usize) -> Result<()> {
    println!(
        "\n| Output | Cursor-only copy p50 µs | p99 µs | max µs |\n| --- | ---: | ---: | ---: |"
    );

    for size in SIZES {
        let _deadline = Deadline::arm(120, "capture benchmark");
        println!(
            "{}",
            cursor_only_row(size, &stats(&cursor_only(bin, size, frames)?)?)
        );
    }

    Ok(())
}

fn idle_rows(bin: &Path) -> Result<()> {
    println!("\n| Output | Static share | wakeups/s | wm PSS MiB |\n| --- | --- | ---: | ---: |");

    for size in SIZES {
        for path in ["direct shm", "portal"] {
            let _deadline = Deadline::arm(30, "capture benchmark");

            let (wakeups, pss) = if path == "portal" {
                portal_idle(bin, size)?
            } else {
                idle(bin, size, "shm")?
            };
            println!("{}", idle_row(size, path, wakeups, pss));
        }
    }

    Ok(())
}

/// Run the wm-portal PipeWire stream bench; it prints its own table.
fn portal_stream_cost() -> Result<()> {
    println!();
    let profile = crate::stage::build::profile();
    let status = Command::new("cargo")
        .args(["test", "--locked", "--profile", &profile, "-p", "wm-portal"])
        .args([
            "--test",
            "portal",
            "stream_cost",
            "--",
            "--ignored",
            "--nocapture",
        ])
        .current_dir(crate::common::repo::root())
        .status()
        .map_err(|e| format!("cargo: {e}"))?;

    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("portal stream_cost failed: {status}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_selection_keeps_only_requested_known_kinds() {
        let selected = vec![
            "sealed".to_owned(),
            "unknown".to_owned(),
            "wlr-shm".to_owned(),
        ];

        assert_eq!(buffers(&selected), vec!["sealed", "wlr-shm"]);
        assert!(buffers(&[]).starts_with(&["shm", "sealed", "wlr-shm", "wlr-sealed"]));
    }
}
