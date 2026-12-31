#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use stilra_os::file_tree::Stage;

const CONF: &str = "8056c2e21c000001.conf";

fn config(kind: u8, stamp: u8) -> String {
    format!("v=6\nnwid=8056c2e21c000001\nts={stamp:016x}\nt={kind:016x}\n")
}

#[test]
fn joins_type_flips_and_replaced_files_are_seen_and_routine_rewrites_are_not() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".zt-files-").unwrap();
    let root = stage.path().to_owned();
    let (home, networks) = (
        root.join("zerotier-one"),
        root.join("zerotier-one/networks.d"),
    );
    let mut files = ZeroTierFiles::watching(vec![networks.clone(), home.clone(), root]).unwrap();
    assert!(!files.changed().unwrap());

    // ZeroTier installs, starts and joins a network.
    fs::create_dir(&home).unwrap();
    assert!(!files.changed().unwrap());
    fs::write(home.join("metrics.prom"), "x").unwrap();
    fs::create_dir(&networks).unwrap();
    fs::write(networks.join(CONF), "\n").unwrap();
    assert!(files.changed().unwrap());
    // Once the configurations are watched, ZeroTier's other files are not.
    fs::write(home.join("metrics.prom"), "y").unwrap();
    assert!(!files.changed().unwrap());

    // In-place rewrites: a new type counts, a refreshed timestamp does not.
    fs::write(networks.join(CONF), config(0, 1)).unwrap();
    assert!(files.changed().unwrap());
    fs::write(networks.join(CONF), config(0, 2)).unwrap();
    assert!(!files.changed().unwrap());
    fs::write(
        networks.join("8056c2e21c000001.local.conf"),
        "allowManaged=1\n",
    )
    .unwrap();
    assert!(!files.changed().unwrap());

    // Replaced by rename.
    fs::write(networks.join("next.tmp"), config(1, 3)).unwrap();
    fs::rename(networks.join("next.tmp"), networks.join(CONF)).unwrap();
    assert!(files.changed().unwrap());
    assert_eq!(
        files.types.values().next().map(|s| s.private),
        Some(Some(false))
    );
    assert!(files.bridged().is_empty());
    // A controller adds an active bridge.
    let mut bridged = config(1, 3).into_bytes();
    bridged.extend(b"S=");
    bridged.extend([0, 0, 2, 0, 0, 0, 0, 1].iter().flat_map(|b| match b {
        0 => b"\\0".to_vec(),
        other => vec![*other],
    }));
    bridged.push(b'\n');
    fs::write(networks.join(CONF), &bridged).unwrap();
    assert!(files.changed().unwrap());
    assert_eq!(files.bridged().len(), 1);

    // Leaving, then the whole directory going away and coming back.
    fs::remove_file(networks.join(CONF)).unwrap();
    assert!(files.changed().unwrap());
    fs::remove_dir_all(&networks).unwrap();
    assert!(!files.changed().unwrap());
    fs::create_dir(&networks).unwrap();
    fs::write(networks.join(CONF), config(0, 4)).unwrap();
    assert!(files.changed().unwrap());
    fs::write(networks.join(CONF), config(1, 5)).unwrap();
    assert!(files.changed().unwrap());
}
