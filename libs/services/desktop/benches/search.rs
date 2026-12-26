//! Launcher search start to first file result, with the persisted indexes off, cold and warm.
//! Needs a prepared tree: `HOME`, `XDG_DATA_HOME`, `XDG_DATA_DIRS` and `XDG_CACHE_HOME` point
//! at a throwaway directory holding many `.desktop` files and a deep home tree with a file
//! named `needle-target.txt` (see `STILRA_BENCH_QUERY`, default `needle-target`).
//! Run with `just bench stilra-desktop search --head-only`.

use std::{os::fd::AsFd, time::Duration};

use stilra_desktop::search::{Search, file_index_changed};
use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_sys::{event::wait_readable, opt::with_opt};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// What to wait for after asking for a query.
#[derive(Clone, Copy)]
enum Until {
    /// The first snapshot (applications answered).
    Apps,
    /// A snapshot that lists a file.
    File,
    /// The file walk finished.
    Complete,
}

/// Start a search, ask for `query`, and return once `until` holds.
fn first_file(query: &str, until: Until) -> usize {
    ask(&Search::start(8).unwrap(), query, until)
}

fn ask(search: &Search, query: &str, until: Until) -> usize {
    let generation = search.query(query);

    loop {
        assert!(wait_readable(search.as_fd(), Duration::from_secs(30)).unwrap());

        if let Some(found) = search.take()
            && found.generation == generation
            && match until {
                Until::Apps => true,
                Until::File => !found.files.is_empty() || !found.scanning,
                Until::Complete => !found.scanning,
            }
        {
            return found.files.len();
        }
    }
}

fn clear_cache() {
    if let Some(cache) = stilra_os_api::xdg::cache_home() {
        let _ = std::fs::remove_dir_all(cache.join("stilra-desktop"));
    }
}

fn main() {
    let mut bench = Bench::from_args();
    let query = std::env::var("STILRA_BENCH_QUERY").unwrap_or_else(|_| "needle-target".into());
    assert!(
        first_file(&query, Until::File) > 0,
        "prepared tree has no match for the query"
    );

    // What every start with a persisted index does on a worker.
    with_opt("launcher-index-cache", true, || {
        first_file(&query, Until::Complete);
        std::thread::sleep(Duration::from_millis(500));
        assert!(!file_index_changed());
        bench.run("revalidate, unchanged", file_index_changed);

        // Typing on: a common letter, a word with a typo, and a name in a folder.
        let search = Search::start(8).unwrap();
        for query in ["n", "reprot", "work/a"] {
            ask(&search, query, Until::Complete);
            bench.run(&format!("typing/{}", query.replace('/', "-")), || {
                ask(&search, black_box(query), Until::Complete)
            });
        }
    });

    for (name, until) in [
        ("apps", Until::Apps),
        ("first-file", Until::File),
        ("complete", Until::Complete),
    ] {
        // Seed both caches: a walk abandoned before it completes is never saved.
        with_opt("launcher-index-cache", true, || {
            first_file(&query, Until::Complete);
            std::thread::sleep(Duration::from_millis(500));
        });
        bench.run_switch(&format!("{name}/warm"), "launcher-index-cache", || {
            first_file(black_box(&query), until)
        });
        with_opt("launcher-index-cache", true, || {
            bench.run(&format!("{name}/cold-with-cache-switch"), || {
                clear_cache();
                first_file(black_box(&query), until)
            });
        });
    }
}
