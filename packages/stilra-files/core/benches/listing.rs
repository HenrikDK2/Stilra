//! Opening one big folder and deleting many of its rows: the work that runs between a
//! folder's reply and its first frame. Run with `just bench files-core listing`.

use files_core::{Entries, Kind, Sort};
use stilra_microbench::{Bench, black_box};

const FILES: usize = 100_000;

/// Names in the scattered order a directory returns them.
fn listing() -> Entries {
    let mut entries = Entries::default();
    for index in 0..FILES as u64 {
        let number = index.wrapping_mul(2_654_435_761) % 1_000_003;
        entries
            .push(format!("IMG_2026_{number:07}.jpg").as_ref(), Kind::File)
            .expect("fixture entry");
    }
    entries
}

fn main() {
    let mut bench = Bench::from_args();

    bench.run("listing/build_100k", || black_box(listing().len()));
    bench.run("listing/first_view_100k", || {
        let mut entries = listing();
        entries.view(Sort::default(), false, "");
        black_box(entries.visible().len())
    });
    // What is left for the window when the listing worker ordered the folder.
    bench.run("listing/refilter_100k", {
        let mut entries = listing();
        move || {
            entries.view(Sort::default(), false, "");
            black_box(entries.visible().len())
        }
    });
    bench.run("listing/remove_2k_of_100k", || {
        let mut entries = listing();
        entries.view(Sort::default(), false, "");
        let gone: Vec<_> = entries.visible().iter().copied().step_by(50).collect();
        for batch in gone.chunks(512) {
            entries.remove_all(batch);
        }
        black_box(entries.len())
    });
}
