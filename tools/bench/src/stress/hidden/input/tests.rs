use super::*;
use std::io::{BufReader, Cursor};
use std::process::{Command, Stdio};

#[test]
fn partial_readiness_lines_and_missing_acknowledgements_are_bounded() {
    let mut child = Command::new("sh")
        .args(["-c", "printf rea; exec sleep 30"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let replies = Replies::new(BufReader::new(child.stdout.take().unwrap()));
    let start = Instant::now();
    assert!(replies.wait("ready", Duration::from_millis(10)).is_err());
    assert!(replies.wait("", Duration::from_millis(10)).is_err());
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
fn readiness_ignores_noise_and_reports_closed_streams() {
    let replies = Replies::new(Cursor::new(b"noise\nnot ready\nready\n123\n"));
    assert_eq!(replies.wait("ready", TIMEOUT).unwrap(), "ready\n");
    assert_eq!(replies.wait("", TIMEOUT).unwrap(), "123\n");
    assert!(replies.wait("", TIMEOUT).unwrap_err().contains("closed"));
}

#[test]
fn malformed_unterminated_readiness_cannot_allocate_an_unbounded_line() {
    let replies = Replies::new(Cursor::new(vec![b'x'; LINE_BYTES as usize + 1]));
    assert!(
        replies
            .wait("ready", TIMEOUT)
            .unwrap_err()
            .contains("exceeds")
    );
}
