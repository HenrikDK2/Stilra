use super::*;
use crate::fileops::Job;

#[test]
fn changed_link_is_not_the_confirmed_entry() {
    use std::os::unix::fs::symlink;
    let dir = stilra_os::file_tree::Stage::with_prefix(Path::new("/tmp"), ".delete-").unwrap();
    let path = dir.path().join("link");
    let target = dir.path().join("file");
    fs::write(&target, "mine").unwrap();
    symlink(&target, &path).unwrap();
    let mut job = Job::prepare_delete(vec![path.clone()]).unwrap();
    let item = job.pending.pop_front().unwrap();
    fs::rename(&path, dir.path().join("old")).unwrap();
    symlink(&target, &path).unwrap();
    assert!(job.step(&item, None).is_err());
    assert!(path.is_symlink());
    let mut job = Job::prepare_delete(vec![path.clone()]).unwrap();
    let item = job.pending.pop_front().unwrap();
    assert!(job.step(&item, None).is_ok());
    assert!(!path.is_symlink());
    assert_eq!(fs::read(&target).unwrap(), b"mine");
}

#[test]
fn replacing_either_half_protects_the_pair() {
    for replace_record in [true, false] {
        let dir = stilra_os::file_tree::Stage::with_prefix(Path::new("/tmp"), ".delete-").unwrap();
        let path = dir.path().join("item");
        let record = dir.path().join("info");
        fs::write(&path, "first").unwrap();
        fs::write(&record, "original").unwrap();
        let item = removal(path.clone(), Some(record.clone()), false).unwrap();
        let replace = if replace_record { &record } else { &path };
        fs::rename(replace, dir.path().join("old")).unwrap();
        fs::write(replace, "new").unwrap();
        assert!(empty_item(&item).is_err());
        assert_eq!(fs::read(replace).unwrap(), b"new");
        assert!(path.exists() && record.exists());
    }
}

#[test]
fn orphan_is_preserved_when_counterpart_appears() {
    let dir = stilra_os::file_tree::Stage::with_prefix(Path::new("/tmp"), ".delete-").unwrap();
    let path = dir.path().join("item");
    let record = dir.path().join("info");
    fs::write(&record, "original").unwrap();
    let item = removal(record.clone(), Some(path.clone()), true).unwrap();
    fs::write(&path, "new").unwrap();
    assert!(empty_item(&item).is_err());
    assert!(path.exists() && record.exists());
    let pair = removal(path.clone(), Some(record.clone()), false).unwrap();
    empty_item(&pair).unwrap();
    assert!(!path.exists() && !record.exists());
}
