use std::{
    ffi::CString,
    fs, io,
    os::{
        fd::AsFd,
        unix::fs::{MetadataExt, symlink},
    },
};

use super::{
    open_dir_at, open_dir_path, parse_dirents, read_dir_cstrs, stat_cstr_at, stat_open_walk,
};

fn linux_makedev((major, minor): (u32, u32)) -> u64 {
    let major = u64::from(major);
    let minor = u64::from(minor);
    ((major & 0x0000_0fff) << 8)
        | ((major & 0xffff_f000) << 32)
        | (minor & 0x0000_00ff)
        | ((minor & 0xffff_ff00) << 12)
}

#[test]
fn walk_primitives_match_std_and_skip_symlinks() {
    let root = std::env::temp_dir().join(format!(
        "stilra-walk-test-{}-{}",
        std::process::id(),
        crate::time::monotonic_ns()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::write(root.join("file.bin"), b"hello world").unwrap();
    fs::hard_link(root.join("file.bin"), root.join("hard.bin")).unwrap();
    symlink("sub", root.join("dir-link")).unwrap();

    let dir = open_dir_path(&root).unwrap();
    let root_stat = stat_open_walk(dir.as_fd()).unwrap();
    assert!(root_stat.is_directory());
    let std_root = fs::symlink_metadata(&root).unwrap();
    assert_eq!(linux_makedev(root_stat.dev), std_root.dev());
    assert_eq!(root_stat.ino, std_root.ino());

    let mut seen = Vec::new();
    let mut buf = vec![0u8; 32 * 1024];
    read_dir_cstrs(dir.as_fd(), &mut buf, |name, _dtype| {
        let stat = stat_cstr_at(dir.as_fd(), name).unwrap();
        seen.push((name.to_string_lossy().into_owned(), stat));
    })
    .unwrap();
    seen.sort_by(|a, b| a.0.cmp(&b.0));

    let names: Vec<_> = seen.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["dir-link", "file.bin", "hard.bin", "sub"]);

    let file_std = fs::symlink_metadata(root.join("file.bin")).unwrap();
    let file_stat = seen.iter().find(|(n, _)| n == "file.bin").unwrap().1;
    assert_eq!(file_stat.size, 11);
    assert_eq!(file_stat.ino, file_std.ino());
    assert_eq!(file_stat.nlink, 2);
    assert_eq!(file_stat.modified, file_std.mtime());
    assert_eq!(linux_makedev(file_stat.dev), file_std.dev());

    // Symlink to directory must not be opened as a directory.
    assert!(open_dir_at(dir.as_fd(), c"dir-link").is_err());
    // Traversal names must be rejected.
    assert_eq!(
        open_dir_at(dir.as_fd(), c"..").unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(
        open_dir_at(dir.as_fd(), c"sub/x").unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );

    // Real subdirectory opens cleanly.
    let sub = open_dir_at(dir.as_fd(), &CString::new("sub").unwrap()).unwrap();
    assert!(stat_open_walk(sub.as_fd()).unwrap().is_directory());

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn parse_dirents_rejects_corrupt_records() {
    // Truncated header.
    assert!(parse_dirents(&[0u8; 10], &mut |_, _| {}).is_err());

    // reclen smaller than header.
    let mut bad_len = vec![0u8; 24];
    bad_len[16..18].copy_from_slice(&4u16.to_ne_bytes());
    assert!(parse_dirents(&bad_len, &mut |_, _| {}).is_err());

    // reclen past slice end.
    let mut over = vec![0u8; 24];
    over[16..18].copy_from_slice(&40u16.to_ne_bytes());
    assert!(parse_dirents(&over, &mut |_, _| {}).is_err());

    // Missing NUL terminator.
    let mut no_nul = vec![b'a'; 24];
    no_nul[16..18].copy_from_slice(&24u16.to_ne_bytes());
    assert!(parse_dirents(&no_nul, &mut |_, _| {}).is_err());
}
