//! Time the `.desktop` scan: listing, an exact-name lookup, a lookup that
//! falls through to parsing every entry, and the raw read cost of the same
//! files. Run `cargo run --release -p stilra-desktop --example desktop_bench`.

use std::fs;
use std::time::Instant;
use stilra_desktop::Applications;

fn main() {
    let start = Instant::now();
    let applications = Applications::installed();
    println!("list {:.0} us", micros(start));

    let start = Instant::now();
    let found = applications.find("firefox").is_some();
    println!("exact lookup (found {found}) {:.0} us", micros(start));

    let start = Instant::now();
    let found = applications.find("no-such-app-id").is_some();
    println!(
        "miss lookup, parses all (found {found}) {:.0} us",
        micros(start)
    );

    let start = Instant::now();
    let count = applications.visible().len();
    println!("visible ({count}) {:.0} us", micros(start));

    let start = Instant::now();
    let mut bytes = 0;
    let mut files = 0;

    for dir in stilra_desktop::application_dirs() {
        let Ok(listing) = fs::read_dir(dir) else {
            continue;
        };

        for file in listing.flatten() {
            bytes += fs::read(file.path()).map_or(0, |data| data.len());
            files += 1;
        }
    }

    println!(
        "raw read of {files} files, {bytes} B: {:.0} us",
        micros(start)
    );
}

fn micros(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1e6
}
