//! Per-library table of `/proc/self/smaps`: every file-backed path with its mappings, size,
//! Rss and Pss, so the wm's own libraries and the ones it maps for the GPU stack rank by cost.
use std::{
    collections::BTreeMap,
    io::{self, Write},
};

use stilra_trace::profile::json_string;

use super::smaps::Vma;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Library {
    pub mappings: u64,
    pub size_kib: u64,
    pub rss_kib: u64,
    pub pss_kib: u64,
}

/// Regular files only: not memfds, device nodes, SysV segments or kernel pseudo-files.
fn library(path: &str) -> bool {
    path.starts_with('/')
        && !["/memfd:", "/dev/", "/SYSV", "/anon_inode:"]
            .iter()
            .any(|prefix| path.starts_with(prefix))
}

pub(super) fn table(vmas: &[Vma]) -> Vec<(&str, Library)> {
    let mut libraries: BTreeMap<&str, Library> = BTreeMap::new();

    for vma in vmas.iter().filter(|vma| library(&vma.path)) {
        let entry = libraries.entry(vma.path.as_str()).or_default();

        entry.mappings += 1;
        entry.size_kib += vma.size() / 1024;
        entry.rss_kib += vma.rss;
        entry.pss_kib += vma.pss;
    }

    let mut rows: Vec<_> = libraries.into_iter().collect();
    // perf-ok: stable order matters (ties keep the path order)
    rows.sort_by_key(|(_, library)| std::cmp::Reverse(library.pss_kib));
    rows
}

/// `"libraries":[{"path":…,"mappings":…,"size_kib":…,"rss_kib":…,"pss_kib":…}…]`
pub(super) fn write(out: &mut impl Write, vmas: &[Vma]) -> io::Result<()> {
    out.write_all(br#""libraries":["#)?;

    for (index, (path, library)) in table(vmas).iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        out.write_all(br#"{"path":"#)?;
        json_string(out, path)?;
        write!(
            out,
            r#","mappings":{},"size_kib":{},"rss_kib":{},"pss_kib":{}}}"#,
            library.mappings, library.size_kib, library.rss_kib, library.pss_kib
        )?;
    }

    out.write_all(b"]")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::super::smaps::parse;
    use super::*;

    const SMAPS: &str = "\
7f0000000000-7f0000004000 r--p 00000000 08:01 11 /usr/lib/libvulkan.so.1
Size:                 16 kB
Rss:                  12 kB
Pss:                  6 kB
7f0000004000-7f0000008000 r-xp 00004000 08:01 11 /usr/lib/libvulkan.so.1
Size:                 16 kB
Rss:                   8 kB
Pss:                   4 kB
7f0000010000-7f0000011000 r--p 00000000 08:01 12 /usr/lib/libc.so.6
Size:                  4 kB
Rss:                   4 kB
Pss:                   1 kB
7f0000020000-7f0000030000 rw-s 00000000 00:01 77 /memfd:pool (deleted)
Size:                 64 kB
Rss:                  64 kB
Pss:                  64 kB
7f0000040000-7f0000041000 rw-p 00000000 00:00 0
Size:                  4 kB
Rss:                   4 kB
Pss:                   4 kB
";

    #[test]
    fn libraries_sum_their_mappings_and_rank_by_pss() {
        let vmas = parse(SMAPS);
        let rows = table(&vmas);

        assert_eq!(
            rows.len(),
            2,
            "memfd and anonymous mappings are not libraries"
        );
        assert_eq!(rows[0].0, "/usr/lib/libvulkan.so.1");
        assert_eq!(
            rows[0].1,
            Library {
                mappings: 2,
                size_kib: 32,
                rss_kib: 20,
                pss_kib: 10
            }
        );
        assert_eq!(rows[1].0, "/usr/lib/libc.so.6");
    }

    #[test]
    fn the_table_is_json() {
        let mut out = Vec::new();
        write(&mut out, &parse(SMAPS)).unwrap();
        let text = String::from_utf8(out).unwrap();

        assert!(text.starts_with(
            r#""libraries":[{"path":"/usr/lib/libvulkan.so.1","mappings":2,"size_kib":32,"rss_kib":20,"pss_kib":10}"#
        ));
    }

    #[test]
    fn every_library_key_has_a_score_area() {
        let mut out = Vec::new();
        write(&mut out, &parse(SMAPS)).unwrap();
        let text = format!("{{{}}}", String::from_utf8(out).unwrap());
        let keys = stilra_score::leaf_paths("snapshot", &text);

        assert_eq!(keys.len(), 5);
        assert_eq!(
            stilra_score::unscored(keys.iter().map(String::as_str)),
            Vec::<&str>::new()
        );
    }
}
