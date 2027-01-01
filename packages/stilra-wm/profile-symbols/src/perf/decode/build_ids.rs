//! Keep DWARF unwinding in perf script, rather than doing it twice on bounded captures.

use super::{command, parse};
use crate::perf::run::Completed;
use std::ffi::OsStr;
use std::fmt::Write;
use std::fs;
use std::path::Path;

pub(super) fn list(perf: &Path, data: &Path, tree: &Path) -> Completed {
    // Only the supervised bench worker owns this marker and a disposable session TMPDIR.
    let bounded = std::env::var_os("STILRA_BENCH_COLLECTOR_OWNER").is_some();
    lookup(perf, data, tree, bounded, |argv| command(argv, None))
}

fn lookup(
    perf: &Path,
    data: &Path,
    tree: &Path,
    bounded: bool,
    run: impl Fn(&[&OsStr]) -> Completed,
) -> Completed {
    let list = |file: &Path| {
        run(&[
            perf.as_os_str(),
            "buildid-list".as_ref(),
            "-i".as_ref(),
            file.as_os_str(),
        ])
    };
    if !bounded || data.file_name() != Some(OsStr::new("perf.data")) || !space_for_index(data, tree)
    {
        return list(data);
    }

    // With only MMAP2 build IDs, perf buildid-list visits every sample to determine hits.
    // Index all mappings on a scratch copy. Never replace the original for script or export.
    let index = tree.join("build-ids.data");
    let injected = run(&[
        perf.as_os_str(),
        "inject".as_ref(),
        "--buildid-all".as_ref(),
        "-i".as_ref(),
        data.as_os_str(),
        "-o".as_ref(),
        index.as_os_str(),
    ]);
    let result = clean(&injected).then(|| list(&index));
    let cleanup = fs::remove_file(index)
        .err()
        .filter(|e| e.kind() != std::io::ErrorKind::NotFound);
    let mut output =
        if let Some(result) = result
            .filter(|r| clean(r) && r.stdout.lines().any(|line| parse::build_id(line).is_some()))
        {
            result
        } else {
            let mut original = list(data);
            write!(original.stderr,
            "\nbuild-id fallback to original recording after incomplete index (inject exit {}): {}",
            injected.returncode,
            injected.stderr.trim()
        ).expect("writing to a String");
            original
        };

    if let Some(error) = cleanup {
        write!(output.stderr, "\nindex cleanup failed: {error}").expect("writing to a String");
    }
    output
}

fn clean(result: &Completed) -> bool {
    result.returncode == 0 && result.stderr.trim().is_empty()
}

// Inject copies the stream and adds a build-ID table. Leave room for report generation.
fn space_for_index(data: &Path, tree: &Path) -> bool {
    let (Ok(input), Ok(space)) = (fs::metadata(data), stilra_sys::fs::statvfs(tree)) else {
        return false;
    };
    space.available > input.len().saturating_mul(2)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;
    use crate::perf::decode::TemporaryDirectory;

    #[test]
    fn only_bounded_cpu_profiles_build_a_temporary_index() {
        let scratch = TemporaryDirectory::new("profile-index-").unwrap();
        let tree = &scratch.0;
        let index = tree.join("build-ids.data");
        for (name, bounded, indexed) in [
            ("perf.data", true, true),
            ("perf.data", false, false),
            ("perf-offcpu.data", true, false),
        ] {
            let data = tree.join(name);
            fs::write(&data, b"recording").unwrap();
            let ids = "0123456789abcdef /bin/wm\nfedcba9876543210 /lib/libgone.so\n";
            let result = lookup(Path::new("perf"), &data, tree, bounded, |argv| {
                if argv[1] == "inject" {
                    assert!(indexed);
                    assert_eq!(argv[2], "--buildid-all");
                    assert_eq!(argv[4], data);
                    assert_eq!(argv[6], index);
                    fs::write(&index, b"index").unwrap();
                    return Completed::default();
                }
                assert_eq!(argv[1], "buildid-list");
                assert_eq!(argv[3], if indexed { &index } else { &data });
                assert_eq!(index.is_file(), indexed);
                Completed {
                    stdout: ids.into(),
                    ..Default::default()
                }
            });
            assert_eq!(result.stdout, ids);
            assert!(!index.exists());
            assert_eq!(fs::read(data).unwrap(), b"recording");
        }
    }

    #[test]
    fn failed_or_incomplete_index_is_removed_before_listing_the_original() {
        let scratch = TemporaryDirectory::new("profile-index-").unwrap();
        let tree = &scratch.0;
        let index = tree.join("build-ids.data");
        let data = tree.join("perf.data");
        fs::write(&data, b"recording").unwrap();
        for failure in ["inject", "buildid-list", "no paths", "warning"] {
            let result = lookup(Path::new("perf"), &data, tree, true, |argv| {
                if argv[1] == "inject" {
                    fs::write(&index, b"partial").unwrap();
                } else if argv[3] == data {
                    assert!(!index.exists());
                    return Completed {
                        stdout: "original".into(),
                        ..Default::default()
                    };
                } else {
                    assert_ne!(failure, "inject");
                    assert_eq!(argv[3], index);
                }
                Completed {
                    returncode: i32::from(argv[1] == failure),
                    stdout: if failure == "no paths" {
                        "0123456789abcdef [vdso]"
                    } else {
                        "0123456789abcdef /bin/wm"
                    }
                    .into(),
                    stderr: if failure == "warning" { "partial" } else { "" }.into(),
                    cut: false,
                }
            });
            assert_eq!(result.stdout, "original");
            assert!(result.stderr.contains("fallback"));
            assert_eq!(fs::read(&data).unwrap(), b"recording");
        }
    }
}
