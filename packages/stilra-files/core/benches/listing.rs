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

const QUERIES: [&str; 5] = ["img_2", "2026_0", "2026_00", "2026_003", "2026_00"];

fn refilter(duplicate: bool) -> impl FnMut() -> usize {
    let mut entries = if duplicate {
        let mut entries = Entries::default();
        for index in 0..FILES {
            let name = format!("IMG_2026_{:07}.jpg", index / 2);
            entries
                .push(name.as_ref(), Kind::File)
                .expect("duplicate basename");
        }
        entries
    } else {
        listing()
    };
    entries.order(Sort::default());
    let mut queries = QUERIES.into_iter().cycle();
    move || {
        let query = queries.next().unwrap();
        entries.view(Sort::default(), false, black_box(query));
        black_box(entries.visible().len())
    }
}

fn main() {
    let mut bench = Bench::from_args();

    bench.run("listing/build_100k", || black_box(listing().len()));
    bench.run("listing/first_view_100k", || {
        let mut entries = listing();
        entries.view(Sort::default(), false, "");
        black_box(entries.visible().len())
    });
    for (name, duplicate) in [
        ("listing/refilter_100k", false),
        ("listing/duplicate_basenames_100k", true),
    ] {
        let mut run = refilter(duplicate);
        let mut selected = false;
        bench.run(name, || {
            selected = true;
            run()
        });
        if !selected {
            continue;
        }
        let mut samples = [0u128; 100];
        for elapsed in &mut samples {
            let start = std::time::Instant::now();
            run();
            *elapsed = start.elapsed().as_nanos();
        }
        samples.sort_unstable();
        eprintln!("{name}: p99 {} ns, max {} ns", samples[98], samples[99]);
    }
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
