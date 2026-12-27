//! Launcher search start to first file result, with the persisted indexes off, cold and warm.
//! Run with `just bench stilra-desktop search --head-only`.

#[path = "search/fixture.rs"]
mod fixture;

use std::{
    os::fd::AsFd,
    path::Path,
    time::{Duration, Instant},
};

use stilra_desktop::search::{Search, file_index_current};
use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_sys::{event::wait_readable, inotify::DirectoryWatch, opt::with_opt};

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

fn clear_cache(cache: &std::path::Path) {
    for name in ["applications", "files"] {
        if let Err(error) = std::fs::remove_file(cache.join(name))
            && error.kind() != std::io::ErrorKind::NotFound
        {
            panic!("clear benchmark cache: {error}");
        }
    }
}

fn main() {
    let cache = fixture::enter();
    let mut bench = Bench::from_args();
    let query = std::env::var("STILRA_BENCH_QUERY").unwrap_or_else(|_| "needle-target".into());
    let query = query.as_str();
    assert!(
        first_file(query, Until::File) > 0,
        "fixture is missing its deep match"
    );

    // What every start with a persisted index does on a worker.
    with_opt("launcher-index-cache", true, || {
        prepare_warm(query, &cache);
        bench.run("revalidate, unchanged", file_index_current);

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
            prepare_warm(query, &cache);
        });
        bench.run_switch(&format!("{name}/warm"), "launcher-index-cache", || {
            first_file(black_box(query), until)
        });
        with_opt("launcher-index-cache", true, || {
            bench.run(&format!("{name}/cold-with-cache-switch"), || {
                clear_cache(&cache);
                first_file(black_box(query), until)
            });
        });
    }
}

fn prepare_warm(query: &str, cache: &Path) {
    std::fs::create_dir_all(cache).unwrap();
    let watch = DirectoryWatch::new(&[cache.to_owned()]).unwrap();
    assert!(first_file(query, Until::Complete) > 0);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !cache.join("files").is_file() || !cache.join("applications").is_file() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero() && wait_readable(watch.as_fd(), remaining).unwrap(),
            "search caches were not published"
        );
        watch.drain(|_| {}).unwrap();
    }

    assert!(
        file_index_current(),
        "settled directory index was not persisted"
    );
    assert!(
        first_file(query, Until::File) > 0,
        "warm index lost the deep match"
    );
}
