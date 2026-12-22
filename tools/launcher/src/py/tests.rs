use super::*;

#[test]
fn normpath_matches_posixpath() {
    for (input, expected) in [
        ("", "."),
        ("/", "/"),
        ("//", "//"),
        ("///a", "/a"),
        ("a/./b/../c/", "a/c"),
        ("../a/..", ".."),
        ("/../a", "/a"),
        ("a/../..", ".."),
    ] {
        assert_eq!(normpath(input.as_bytes()), expected.as_bytes(), "{input}");
    }
}

#[test]
fn split_helpers_match_posixpath() {
    assert_eq!(dirname(b"/a/b//c"), b"/a/b");
    assert_eq!(dirname(b"//c"), b"//");
    assert_eq!(dirname(b"c"), b"");
    assert_eq!(basename(b"/a/b.rlib"), b"b.rlib");
    assert_eq!(extension(b"/a/lib.x.rmeta"), b".rmeta");
    assert_eq!(extension(b"/a/.hidden"), b"");
    assert_eq!(extension(b"/a.b/c"), b"");
    assert_eq!(join(b"a", &[b"b/", b"c"]), b"a/b/c");
    assert_eq!(join(b"a", &[b"/abs", b"c"]), b"/abs/c");
    assert_eq!(
        relpath(b"/x/debug/build/y", b"/x").ok(),
        Some(b"debug/build/y".to_vec())
    );
    assert_eq!(relpath(b"/x", b"/x/a/b").ok(), Some(b"../..".to_vec()));
    assert_eq!(relpath(b"/x", b"/x").ok(), Some(b".".to_vec()));
}

#[test]
fn realpath_resolves_links_and_keeps_missing_tails() {
    let base = std::env::temp_dir().join(format!("stilra-launcher-py-{}", std::process::id()));
    let _ignored = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("real/dir")).unwrap_or_else(|error| panic!("{error}"));
    let link = base.join("link");
    std::os::unix::fs::symlink("real/dir", &link).unwrap_or_else(|error| panic!("{error}"));
    std::os::unix::fs::symlink("loop", base.join("loop")).unwrap_or_else(|error| panic!("{error}"));
    let canonical = std::fs::canonicalize(&base).unwrap_or_else(|error| panic!("{error}"));
    let bytes = |path: &std::path::Path| path.as_os_str().as_encoded_bytes().to_vec();
    let resolved = realpath(&bytes(&link.join("../missing/x"))).unwrap_or_default();
    assert_eq!(resolved, bytes(&canonical.join("real/missing/x")));
    assert_eq!(
        realpath(&bytes(&base.join("loop"))).unwrap_or_default(),
        bytes(&canonical.join("loop"))
    );

    // Links read for one path answer the next ones alike, a loop between two links included.
    let to = |target: &str, name: &str| {
        std::os::unix::fs::symlink(target, base.join(name))
            .unwrap_or_else(|error| panic!("{error}"));
    };
    to("second/x", "first");
    to("first/y", "second");
    to("../link/dir", "real/up");
    let mut links = crate::realpath::Links::default();
    for _ in 0..2 {
        for name in [
            "link/x",
            "link",
            "first/z",
            "second",
            "first",
            "loop/a",
            "real/up/up",
            "real/../link/..",
            "missing/link",
        ] {
            let path = bytes(&base.join(name));
            let shared = links.realpath(&path).unwrap_or_default();
            assert_eq!(shared, realpath(&path).unwrap_or_default(), "{name}");
        }
    }
    let _ignored = std::fs::remove_dir_all(&base);
}

#[test]
fn os_errors_read_like_python() {
    let error = std::io::Error::from_raw_os_error(2);
    assert_eq!(
        os_error(&error, b"/x"),
        "[Errno 2] No such file or directory: '/x'"
    );
}
