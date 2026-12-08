//! Times recursive folder measurement: the sequential Properties walker against the
//! parallel Details walker. Usage: `folder-size-timing <folder> [rounds]`.

use std::{path::PathBuf, sync::atomic::AtomicBool, time::Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = PathBuf::from(args.next().expect("folder argument"));
    let rounds: usize = args
        .next()
        .map_or(5, |rounds| rounds.parse().expect("rounds"));
    let stop = AtomicBool::new(false);

    for round in 0..rounds {
        let start = Instant::now();
        let old = stilra_os::file_usage::Usage::directory_bytes(path.clone(), &stop);
        let sequential = start.elapsed();
        let start = Instant::now();
        let new = files_ops::folder_size::measure(&path, &stop);
        let parallel = start.elapsed();
        let start = Instant::now();
        let sizing = files_ops::listing::Sizing::default();
        let listed = files_ops::listing::list_sized(&path, &sizing).map(|entries| entries.len());
        let listing = start.elapsed();

        assert_eq!(old, new, "walkers disagree");
        println!(
            "round {round}: sequential {sequential:?} parallel {parallel:?} bytes {new:?} \
             size-sorted listing {listing:?} entries {listed:?}"
        );
    }
}
