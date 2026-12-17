//! Folder open: one listing with metadata and remembered folder sizes, as the loader runs
//! it. Run side by side with `just bench files-ops list-sized`; the folder is synthetic.

use std::path::PathBuf;

use std::ffi::OsString;

use files_ops::listing::{Sizing, list, list_sized, metadata};
use stilra_microbench::{Bench, black_box};

fn folder(files: usize) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("files-ops-listing-{}-{files}", std::process::id()));
    let nested = root.join("a/b/c/d");
    std::fs::create_dir_all(&nested).expect("fixture folder");

    for index in 0..files {
        std::fs::write(nested.join(format!("file-{index:05}.txt")), b"x").expect("fixture file");
    }

    for index in 0..files / 20 {
        std::fs::create_dir(nested.join(format!("folder-{index:04}"))).expect("fixture folder");
    }

    nested
}

fn main() {
    let mut bench = Bench::from_args();
    let (small, large) = (folder(200), folder(5000));
    let sizing = Sizing::default();

    bench.run_switch("list-sized/200", "files-list-fused-stat", || {
        black_box(list_sized(black_box(&small), &sizing))
    });
    bench.run_switch("list-sized/5000", "files-list-fused-stat", || {
        black_box(list_sized(black_box(&large), &sizing))
    });

    for (label, dir) in [("200", &small), ("5000", &large)] {
        let names: Vec<OsString> = {
            let entries = list(dir).expect("list");
            entries
                .all()
                .filter_map(|id| entries.name(id).map(OsString::from))
                .collect()
        };
        bench.run_switch(&format!("metadata/{label}"), "files-meta-stat-at", || {
            black_box(metadata(dir.clone(), names.clone()))
        });
    }

    for dir in [small, large] {
        let _ = std::fs::remove_dir_all(dir.ancestors().nth(4).expect("fixture root"));
    }
}
