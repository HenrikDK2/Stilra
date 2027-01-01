#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use std::{
    ffi::CString,
    fs,
    os::{fd::AsFd, unix::fs::symlink},
    path::PathBuf,
};

use stilra_sys::stat_at::walk::{open_dir_path, stat_open_walk};

use super::{
    job::ScanJob,
    open::{OpenOutcome, open_deferred},
};

fn temp_root(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "stilra-folder-size-{label}-{}-{}",
        std::process::id(),
        stilra_sys::time::monotonic_ns()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn stepwise_open_deferred_rejects_intermediate_symlink_component() {
    let root = temp_root("stepwise-symlink");
    let real_target = root.join("target/leaf");
    fs::create_dir_all(&real_target).unwrap();
    symlink(root.join("target"), root.join("link")).unwrap();

    let job = ScanJob::new(0, 0, root.clone(), false, 0, false);
    let root_fd = open_dir_path(&root).unwrap();
    let root_stat = stat_open_walk(root_fd.as_fd()).unwrap();
    job.set_root(root_fd, root_stat.dev, None);

    let via_real = open_deferred(
        &job,
        &[
            CString::new("target").unwrap(),
            CString::new("leaf").unwrap(),
        ],
    );
    assert!(matches!(via_real, OpenOutcome::Opened(_)));

    // Swapping an intermediate component to a symlink must fail closed.
    let via_link = open_deferred(
        &job,
        &[CString::new("link").unwrap(), CString::new("leaf").unwrap()],
    );
    assert!(matches!(via_link, OpenOutcome::Failed));

    let _ = fs::remove_dir_all(&root);
}
