use super::*;
use crate::{Image, published::encode};
use std::{
    io::Read,
    os::unix::fs::PermissionsExt,
    sync::atomic::{AtomicUsize, Ordering},
};
use stilra_test::Sandbox;

/// Whether the service accepts one frame for `output`. A refused client may see its connection
/// reset instead of the refusal byte.
fn accepted(socket: &Path, output: &str) -> bool {
    exchange(socket, output).is_ok_and(|answer| answer == *b"A")
}

fn exchange(socket: &Path, output: &str) -> io::Result<[u8; 1]> {
    let image = Image {
        width: 2,
        height: 2,
        pixels: vec![0xff11_2233; 4],
    };
    let mut stream = UnixStream::connect(socket)?;
    let mut message = vec![output.len() as u8];
    message.extend_from_slice(output.as_bytes());
    message.extend_from_slice(&encode(&image)?);
    stream.write_all(&message)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut answer = [0];
    stream.read_exact(&mut answer)?;

    Ok(answer)
}

#[test]
fn a_stalled_client_holds_up_only_its_own_account() {
    let sandbox = Sandbox::new("published-serve");
    let directory = sandbox.join("backdrops");
    let socket = sandbox.join("socket");
    let listener = UnixListener::bind(&socket).unwrap();
    // The second connection comes from account 5002, every other one from 5001.
    let next = AtomicUsize::new(0);
    let store = directory.clone();
    let report: Report = Arc::new(|_| {});
    std::thread::spawn(move || {
        serve_with(&listener, &store, &report, |_| {
            Ok(match next.fetch_add(1, Ordering::SeqCst) {
                1 => 5002,
                _ => 5001,
            })
        });
    });

    let stalled = UnixStream::connect(&socket).unwrap();
    assert!(accepted(&socket, "DP-1"), "another account");
    assert!(directory.join("5002/DP-1").is_file());

    assert!(!accepted(&socket, "DP-1"), "same account, busy");
    assert!(!directory.join("5001/DP-1").exists());

    drop(stalled);
    let released = (0..10_000).any(|_| {
        std::thread::yield_now();
        accepted(&socket, "DP-2")
    });
    assert!(released, "slot released");
    assert!(directory.join("5001/DP-2").is_file());
}

/// Named risk: with two monitors the login screen lacks one, because both frames arrive at once.
#[test]
fn frames_of_several_outputs_published_at_once_are_all_stored() {
    let sandbox = Sandbox::new("published-together");
    let directory = sandbox.join("backdrops");
    let socket = sandbox.join("socket");
    let listener = UnixListener::bind(&socket).unwrap();
    let store = directory.clone();
    let report: Report = Arc::new(|_| {});
    std::thread::spawn(move || serve(&listener, &store, &report));
    let start = std::sync::Barrier::new(3);
    let image = Image {
        width: 1024,
        height: 1024,
        pixels: vec![0xff11_2233; 1024 * 1024],
    };

    std::thread::scope(|scope| {
        for output in ["DP-1", "DP-2", "DP-3"] {
            let (start, socket, image) = (&start, &socket, &image);
            scope.spawn(move || {
                start.wait();
                crate::published::publish(socket, output, image).unwrap();
            });
        }
    });

    let uid = peercred::effective_uid();
    assert_eq!(crate::published::read_account(&directory, uid).len(), 3);
}

#[test]
fn the_gate_admits_one_client_per_account_and_caps_the_total() {
    let gate = Arc::new(Gate::default());
    let first = gate.admit(1).unwrap();
    assert!(gate.admit(1).is_none());

    let mut others = Vec::new();

    for uid in 2..=MAX_CLIENTS as u32 {
        others.push(gate.admit(uid).expect("a free slot"));
    }

    assert!(gate.admit(999).is_none(), "every slot busy");

    drop(first);
    assert!(gate.admit(1).is_some());
}

#[test]
fn sweep_removes_only_orphaned_temporary_frames() {
    let sandbox = Sandbox::new("published-sweep");
    let directory = sandbox.join("backdrops");
    let account = directory.join("5001");
    fs::create_dir_all(&account).unwrap();
    fs::set_permissions(&account, fs::Permissions::from_mode(0o700)).unwrap();

    for name in ["DP-1", ".DP-1.tmp-42-0", ".notes", ".x.tmp"] {
        fs::write(account.join(name), b"x").unwrap();
    }

    let foreign = directory.join("spare");
    fs::create_dir_all(&foreign).unwrap();
    fs::write(foreign.join(".DP-1.tmp-1-1"), b"x").unwrap();

    let keep = [
        ".x.tmp-",
        ".x.tmp-1-a",
        ".x.tmp-1-2-extra",
        ".x.tmp-00-2",
        ".x.tmp-0-0",
        ".x.tmp-+1-1",
        ".x.tmp-1-18446744073709551616",
        "DP.tmp-1-2",
    ];
    for name in keep {
        fs::write(account.join(name), b"x").unwrap();
    }

    let nested = account.join(".DP.tmp-old.tmp-1-2");
    fs::write(&nested, b"x").unwrap();
    sweep(&directory);
    for name in keep {
        assert!(account.join(name).exists(), "{name}");
    }

    assert!(!nested.exists());

    assert!(account.join("DP-1").exists());
    assert!(!account.join(".DP-1.tmp-42-0").exists());
    assert!(account.join(".notes").exists());
    assert!(account.join(".x.tmp").exists());
    assert!(foreign.join(".DP-1.tmp-1-1").exists(), "not an account");
}
