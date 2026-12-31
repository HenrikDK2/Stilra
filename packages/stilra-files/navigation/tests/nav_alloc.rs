//! Zero-allocation hot-path verification for navigation state lookups and size-cache queries.

use std::{ffi::OsStr, path::Path};

use files_core::{Entries, Kind};
use files_navigation::Navigation;
use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn count_allocs(work: impl FnOnce()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();
    after - before
}

#[test]
fn navigation_hot_lookups_allocate_zero() {
    let root = Path::new("/tmp/files-nav-alloc-root");
    let mut nav = Navigation::new(root.to_path_buf());
    nav.generation = 2;
    nav.installed_generation = Some(2);
    let mut entries = Entries::default();
    let dir_a = entries.push(OsStr::new("alpha"), Kind::Directory).unwrap();
    let dir_b = entries.push(OsStr::new("beta"), Kind::Directory).unwrap();
    entries.set_directory_size(dir_a, Some(4096));
    nav.size_cache.remember(root, &entries);

    let allocs = count_allocs(|| {
        for _ in 0..64 {
            assert!(nav.installed(root));
            assert!(nav.size_cache.has_folder(root));
            assert!(!nav.folder_sizes.is_active(dir_a));
            assert!(!nav.folder_sizes.is_active(dir_b));
        }
    });

    assert_eq!(
        allocs, 0,
        "navigation hot-path lookups must allocate zero bytes, got {allocs} allocs"
    );
}
