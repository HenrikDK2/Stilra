use super::super::scan::{Seen, look_with, read, starting};
use super::*;
use std::fs;

#[test]
fn diagnostic_observations_require_the_original_generation() {
    let pid = std::process::id();
    let (_, started) = generation(pid).unwrap();
    let row = observation(Process { pid, started }).unwrap();
    assert!(row[7] > 0);
    assert!(
        observation(Process {
            pid,
            started: started + 1
        })
        .is_none()
    );
}

fn marked(owned: &Owned) -> Child {
    Command::new("sleep")
        .arg("30")
        .env(OWNER, &owned.marker)
        .spawn()
        .unwrap()
}

/// What one read returned, for a failure message. An environment may hold secrets: it is only
/// measured and compared.
fn describe(name: &str, result: &std::io::Result<Vec<u8>>) -> String {
    let bytes = match result {
        Ok(bytes) => bytes,
        Err(error) => return format!("{name}: {error}"),
    };
    if name == "stat" {
        return format!("stat: {}", String::from_utf8_lossy(bytes).trim_end());
    }
    let ours = fs::read("/proc/self/environ").is_ok_and(|own| own == *bytes);
    let marked = bytes
        .windows(OWNER.len())
        .any(|window| window == OWNER.as_bytes());
    format!(
        "{name}: {} bytes, marker {marked}, ours {ours}",
        bytes.len()
    )
}

/// `spawn` returns while the kernel still sets the new program up.
#[test]
fn a_process_seen_right_after_its_start_is_never_taken_for_a_stranger() {
    let owned = Owned::new(Path::new("fresh"));
    let expected = format!("{OWNER}={}", owned.marker);
    let mut strangers = Vec::new();
    for _ in 0..200 {
        let mut child = marked(&owned);
        let mut reads = Vec::new();
        let seen = look_with(child.id(), expected.as_bytes(), &mut |name| {
            let result = read(child.id(), name);
            reads.push(describe(name, &result));
            result
        });
        if matches!(seen, Seen::Other) {
            strangers.push(reads);
        }
        child.kill().unwrap();
        child.wait().unwrap();
    }
    assert!(strangers.is_empty(), "of 200: {strangers:#?}");
}

/// The kernel lets `spawn` return just before the child gets its own memory: until then `/proc`
/// shows the child with our environment and our stack.
#[test]
fn a_child_that_still_has_our_memory_is_starting() {
    let owned = Owned::new(Path::new("borrowed"));
    let expected = format!("{OWNER}={}", owned.marker);
    let mut child = marked(&owned);
    let ours = |name: &str| read(std::process::id(), name);

    let before = look_with(child.id(), expected.as_bytes(), &mut |name| ours(name));
    // The new program is there from the second read on.
    while !matches!(look(child.id(), expected.as_bytes()), Seen::Owner(_)) {
        std::thread::yield_now();
    }
    let mut reads = 0;
    let between = look_with(child.id(), expected.as_bytes(), &mut |name| {
        reads += 1;
        if reads == 1 {
            return ours(name);
        }
        read(child.id(), name)
    });
    child.kill().unwrap();
    child.wait().unwrap();

    assert!(matches!(before, Seen::Starting));
    assert!(matches!(between, Seen::Owner(process) if process.pid == child.id()));
}

#[test]
fn a_started_child_with_our_environment_is_a_stranger() {
    let owned = Owned::new(Path::new("inherited"));
    let expected = format!("{OWNER}={}", owned.marker);
    let mut child = Command::new("sleep").arg("30").spawn().unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    let seen = loop {
        let seen = look(child.id(), expected.as_bytes());
        if !matches!(seen, Seen::Starting) || Instant::now() > end {
            break seen;
        }
    };
    child.kill().unwrap();
    child.wait().unwrap();

    assert!(matches!(seen, Seen::Other));
    assert!(matches!(
        look(std::process::id(), expected.as_bytes()),
        Seen::Other
    ));
}

#[test]
fn closing_waits_for_a_helper_that_is_still_starting() {
    let mut owned = Owned::new(Path::new("starting"));
    let mut helper = marked(&owned);
    let pid = helper.id();
    let ready = Instant::now() + Duration::from_millis(100);
    owned
        .close_with(&move |seen, expected| {
            if seen == pid && Instant::now() < ready {
                return Seen::Starting;
            }
            look(seen, expected)
        })
        .unwrap();
    let ended = helper.try_wait().unwrap();
    let _ = helper.kill();
    helper.wait().unwrap();
    assert!(ended.is_some(), "the helper outlived the cleanup");
}

#[test]
fn only_a_live_program_without_a_code_end_is_starting() {
    let stat = |state: &str, flags: u32, end: u64| {
        let mut fields = vec!["0".to_owned(); 50];
        fields[0] = state.into();
        fields[6] = flags.to_string();
        fields[24] = end.to_string();
        format!("7 (a) b) {}", fields.join(" "))
    };
    assert!(starting(&stat("R", 0x40_0000, 0)));
    assert!(!starting(&stat("S", 0x40_0000, 140_000)));
    assert!(!starting(&stat("Z", 0x40_0000, 0)));
    assert!(!starting(&stat("I", 0x0020_8040, 0)));
    assert!(!starting("7 (a) R 1"));
    let own = fs::read_to_string("/proc/self/stat").unwrap();
    assert!(!starting(&own));
}
