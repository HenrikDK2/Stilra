//! Clipboard requests while the compositor has no free descriptor.

use super::*;

/// The compositor reaches its descriptor limit with many clients: a clipboard request must then
/// not end the connection that every X11 window hangs on.
#[test]
fn a_request_is_refused_without_a_free_descriptor() {
    const CHILD: &str = "STILRA_X11_CLIPBOARD_NOFILES_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let result = std::process::Command::new("sh")
            .args(["-c", "ulimit -n 64 && exec \"$@\"", "x11-limit"])
            .arg(std::env::current_exe().unwrap())
            .args([
                "a_request_is_refused_without_a_free_descriptor",
                "--test-threads=1",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let output = String::from_utf8_lossy(&result.stdout);
        assert!(output.contains("running 1 test"), "{output}");
        assert!(result.status.success(), "{output}");
        return;
    }

    let poll = Poll::new().unwrap();
    let mut selection = Selection::default();
    let (mut conn, mut peer) = ready_connection();
    let mut held = Vec::new();
    while let Ok(file) = File::open("/dev/null") {
        held.push(file);
    }

    selection
        .answer(&mut conn, REQUEST, &poll, |_| {
            unreachable!("no pipe to write to")
        })
        .unwrap();
    drop(held);
    conn.flush().unwrap();
    let mut sent = [0; 44];
    peer.read_exact(&mut sent).unwrap();
    assert_notify(&sent, 0);
    assert_eq!(selection.count(true), 0);
}
