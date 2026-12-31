#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn embedded_parentheses_and_newlines_preserve_identity_and_ticks() {
    let line = "42 (a) b (c\n)) T 1 2 3 4 5 0 7 8 9 10 101 20 30 40 19 -1 9 0 12345 0";
    let info = parse_stat(line).unwrap();
    assert_eq!(info.name, "a) b (c\n)");
    assert_eq!(info.ticks, 121);
    assert_eq!(info.threads, 9);
    assert_eq!(info.nice, -1);
    assert_eq!(info.state, 'T');
    assert_eq!(
        info.key,
        Key {
            pid: 42,
            start_ticks: 12345
        }
    );
    assert!(stat_identity("42 (exited) Z 0").is_none());
}

#[test]
fn pinned_directory_observation_agrees_with_the_live_process_identity() {
    let pid = std::process::id();
    let uid = stilra_sys::peercred::effective_uid();
    let (row, _) = read(pid, uid, &Catalog::default(), &mut vec![]).unwrap();
    let bytes = std::fs::read("/proc/self/stat").unwrap();
    let stat = String::from_utf8_lossy(&bytes);
    let (key, _, _) = stat_identity(&stat).unwrap();
    assert_eq!(row.key, key);
    assert_eq!(row.uid, uid);
    assert_eq!(row.scope, Scope::Application);
    assert!(row.threads > 0);
    assert_eq!(row.network, None);
}

#[test]
fn an_interruptible_leader_does_not_make_worker_activity_disappear() {
    let root = stilra_test::Sandbox::new("task-stat");
    let uid = stilra_sys::peercred::effective_uid();
    let path = root.path();
    std::fs::write(
        path.join("status"),
        format!("Uid: {uid} {uid} {uid} {uid}\n"),
    )
    .unwrap();
    std::fs::write(path.join("cmdline"), b"stilra-polkit\0--network\0").unwrap();
    let catalog = Catalog::default();
    for (state, expected) in [
        ('R', "Running"),
        ('S', "Running"),
        ('D', "Waiting"),
        ('T', "Suspended"),
        ('t', "Tracing stop"),
        ('Z', "Zombie"),
        ('X', "Dead"),
        ('I', "Idle"),
        ('P', "Parked"),
        ('?', "Unknown"),
    ] {
        let stat = format!(
            "42 (stilra-polkit) {state} 1 2 3 4 5 0 7 8 9 10 101 20 30 40 19 0 9 0 12345 0"
        );
        std::fs::write(path.join("stat"), &stat).unwrap();
        let read = |owner| {
            read_directory(File::open(path).unwrap(), 42, owner, &catalog, &mut vec![])
                .unwrap()
                .0
        };
        let row = read(uid);
        assert_eq!(row.status, expected);
        assert_eq!(row.leader_state, state);
        assert_eq!(row.name, "stilra-polkit");
        assert_eq!(row.display_name(), "stilra-polkit --network");
        assert!(row.protected());
        assert_eq!(row.suspended(), state == 'T');
        assert_eq!(row.key, stat_identity(&stat).unwrap().0);
        let foreign = read(uid.wrapping_add(1));
        assert_eq!(foreign.display_name(), "stilra-polkit");
        assert_eq!(foreign.scope, Scope::System);
    }
}

#[test]
fn missing_io_does_not_redirect_or_truncate_the_next_read() {
    let root = stilra_test::Sandbox::new("task-proc");
    let mut path = root.path().to_owned();
    let mut buffer = Vec::with_capacity(4096);
    let text = "a".repeat(8193);
    std::fs::write(path.join("stat"), &text).unwrap();
    assert!(contents(&mut path, "io", &mut buffer).is_none());
    assert_eq!(contents(&mut path, "stat", &mut buffer).unwrap(), text);
    assert_eq!(path, root.path());
}

#[test]
fn missing_process_and_partial_io_are_unavailable() {
    assert!(read(u32::MAX, 0, &Catalog::default(), &mut vec![]).is_none());
    assert_eq!(io_bytes("read_bytes: 64\n"), None);
    assert_eq!(
        io_bytes("rchar: 200\nread_bytes: 64\nwrite_bytes: 128\ncancelled_write_bytes: 10"),
        Some(192)
    );
}

#[test]
fn process_status_uses_effective_owner_and_rss_only() {
    let text = "Uid:\t1 2 3 4\nVmSize: 400 kB\nVmRSS: 4 kB\nRssAnon: 2 kB";
    assert_eq!(owner_and_memory(text), Some((2, 4096)));
    assert_eq!(owner_and_memory("VmRSS: 48 kB"), None);
}
