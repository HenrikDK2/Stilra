//! Folder open to every visible tile for 200 photos: sequential decode under the shared
//! loader against the parallel decoders (`files-thumb-parallel`). Needs ImageMagick `convert`
//! to make the photos; the disk cache is off so every run decodes.

use std::{path::PathBuf, process::Command};

use files_ops::thumb::{Limits, Scope, decode_all};
use stilra_microbench::{Bench, black_box};

fn photos(count: usize) -> (PathBuf, Vec<PathBuf>) {
    let root = std::env::temp_dir().join(format!("files-ops-thumbs-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("fixture folder");
    let bases: Vec<PathBuf> = (0..4)
        .map(|index| {
            let path = root.join(format!("base-{index}.jpg"));
            let made = Command::new("convert")
                .args([
                    "-seed",
                    &index.to_string(),
                    "-size",
                    "3000x2000",
                    "plasma:fractal",
                ])
                .args(["-quality", "88"])
                .arg(&path)
                .status()
                .is_ok_and(|status| status.success());
            assert!(
                made,
                "ImageMagick convert is required for the photo fixture"
            );
            path
        })
        .collect();
    let paths = (0..count)
        .map(|index| {
            let path = root.join(format!("photo-{index:04}.jpg"));
            std::fs::copy(&bases[index % bases.len()], &path).expect("fixture photo");
            path
        })
        .collect();

    (root, paths)
}

fn main() {
    let mut bench = Bench::from_args();
    let (root, paths) = photos(200);
    let limits = Limits {
        scope: Scope::All,
        disk: 0,
        ..Limits::default()
    };

    bench.run_switch("thumbs/200", "files-thumb-parallel", || {
        black_box(decode_all(black_box(&paths), (240, 240), limits))
    });

    // Peak resident set of the whole run: the serial arm alone peaks near one decode.
    if let Ok(status) = std::fs::read_to_string("/proc/self/status")
        && let Some(peak) = status.lines().find(|line| line.starts_with("VmHWM"))
    {
        eprintln!("peak RSS {peak}");
    }

    let _ = std::fs::remove_dir_all(root);
}
