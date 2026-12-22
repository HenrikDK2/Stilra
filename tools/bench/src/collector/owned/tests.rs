use super::super::scan::{Seen, starting};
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

/// `spawn` returns while the kernel still sets the new program up.
#[test]
fn a_process_seen_right_after_its_start_is_never_taken_for_a_stranger() {
    let owned = Owned::new(Path::new("fresh"));
    let expected = format!("{OWNER}={}", owned.marker);
    let mut strangers = 0;
    for _ in 0..200 {
        let mut child = marked(&owned);
        strangers += u32::from(matches!(look(child.id(), expected.as_bytes()), Seen::Other));
        child.kill().unwrap();
        child.wait().unwrap();
    }
    assert_eq!(strangers, 0, "of 200");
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
