use super::choose;
use std::path::{Path, PathBuf};

#[test]
fn the_wrapper_wins_only_when_present() {
    let dir = std::env::temp_dir().join(format!("stilra-session-wm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wrapper = dir.join("stilra-wm");
    let sibling = PathBuf::from("/nix/store/x/bin/stilra-wm");

    let missing = choose(&wrapper, sibling.clone());
    assert!(!missing.wrapper);
    assert_eq!(missing.path, sibling);

    std::os::unix::fs::symlink(Path::new("/nonexistent"), &wrapper).unwrap();
    let present = choose(&wrapper, sibling);
    assert!(present.wrapper);
    assert_eq!(present.path, wrapper);

    std::fs::remove_dir_all(dir).unwrap();
}
