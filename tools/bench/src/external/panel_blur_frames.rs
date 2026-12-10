//! Compose frames of a blur benchmark trace and their summaries.

use crate::common::json::Json;
use crate::stage::public::stats;

/// One compose frame: compose ns, blur tiles built, blur build ns, mapped, record ns.
#[derive(Clone, Copy)]
pub struct Frame {
    pub compose: u64,
    pub tiles: u64,
    pub build: u64,
    pub mapped: bool,
    pub record: u64,
}

/// Changed compose frames of a trace (rows without their time stamp).
pub fn compose_frames(rows: &[Vec<String>], vulkan: bool) -> Vec<Frame> {
    let (tiles_event, compose_event) = if vulkan {
        ("gpu-blur", "gpu-compose-ns")
    } else {
        ("blur-tiles", "compose-ns")
    };
    let (mut tiles, mut build, mut record, mut mapped) = (0, 0, 0, false);
    let mut frames = Vec::new();

    for row in rows {
        let [event, value, ..] = &row[..] else {
            continue;
        };

        let number = value.parse::<u64>().unwrap_or(0);

        if event == "map" {
            mapped = true;
        } else if event == tiles_event {
            tiles += number;
        } else if event == "blur-ns" {
            build += number;
        } else if event == "compose-ns" {
            record = number;
        }

        if event == compose_event {
            frames.push(Frame {
                compose: number,
                tiles,
                build,
                mapped,
                record,
            });
        }

        if event == compose_event || event == "compose-idle-ns" {
            tiles = 0;
            build = 0;
        }
    }

    frames
}

pub fn millis(total: u64) -> Json {
    Json::Num((total as f64 / 1e6 * 1000.0).round() / 1000.0)
}

pub fn sum(frames: &[Frame], pick: impl Fn(&Frame) -> u64) -> u64 {
    frames.iter().map(pick).sum()
}

pub fn series(frames: &[Frame], pick: impl Fn(&Frame) -> u64) -> Json {
    let values: Vec<f64> = frames.iter().map(|frame| pick(frame) as f64).collect();

    stats(&values)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(event: &str, value: &str) -> Vec<String> {
        vec![event.to_owned(), value.to_owned()]
    }

    #[test]
    fn frames_collect_tiles_between_composes() {
        let rows = [
            row("map", "1"),
            row("blur-tiles", "4"),
            row("blur-ns", "900"),
            row("compose-ns", "5000"),
            row("compose-idle-ns", "10"),
            row("compose-ns", "6000"),
        ];
        let frames = compose_frames(&rows, false);

        assert_eq!(frames.len(), 2);
        assert_eq!(
            (frames[0].compose, frames[0].tiles, frames[0].build),
            (5000, 4, 900)
        );
        assert!(frames[0].mapped);
        assert_eq!((frames[1].tiles, frames[1].record), (0, 6000));
    }

    #[test]
    fn vulkan_uses_the_gpu_events() {
        let rows = [
            row("gpu-blur", "2"),
            row("compose-ns", "70"),
            row("gpu-compose-ns", "900"),
        ];
        let frames = compose_frames(&rows, true);

        assert_eq!(frames.len(), 1);
        assert_eq!(
            (frames[0].compose, frames[0].tiles, frames[0].record),
            (900, 2, 70)
        );
    }
}
