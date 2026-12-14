use super::*;
use std::{net::Shutdown, time::Duration};
use stilra_sys::event::wait_readable;

const FORM: &[u8] = b"[VPN Plugin UI]\nVersion=2\n[password]\nShouldAsk=true\n";

// The ordinary child exits when its separate input pipe closes. The fixture
// controls output completion independently, without using the installed helper.
fn dialog() -> (Dialog, UnixStream) {
    let child = Command::new("cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let (output, writer) = UnixStream::pair().unwrap();
    (Dialog::new(child, output).unwrap(), writer)
}

fn exit(dialog: &mut Dialog) {
    dialog.child.0.stdin.take();
    assert!(wait_readable(dialog.process.as_fd(), Duration::from_secs(2)).unwrap());
}

fn finish_output(mut writer: UnixStream) {
    writer.write_all(FORM).unwrap();
    // Signal EOF even while a concurrent child still holds a forked descriptor.
    writer.shutdown(Shutdown::Write).unwrap();
}

#[test]
fn completed_output_is_disarmed_while_exit_is_pending() {
    let (mut dialog, writer) = dialog();
    // A concurrent fork may retain the writer until its child reaches exec.
    let _inherited_writer = writer.try_clone().unwrap();
    finish_output(writer);

    dialog.read_output().unwrap();
    assert!(dialog.output_done);
    assert!(dialog.child.0.try_wait().unwrap().is_none());
    assert!(dialog.poll.try_wait().unwrap().is_none());
    assert!(dialog.ready(false).unwrap().is_none());

    exit(&mut dialog);
    let fields = dialog.ready(false).unwrap().unwrap();
    assert_eq!(fields.required[0].key, "password");
    assert!(dialog.poll.try_wait().unwrap().is_none());
}

#[test]
fn completed_exit_waits_for_output_and_is_disarmed() {
    let (mut dialog, writer) = dialog();
    exit(&mut dialog);

    assert!(dialog.ready(false).unwrap().is_none());
    assert!(dialog.status.unwrap().success());
    assert!(dialog.poll.try_wait().unwrap().is_none());

    finish_output(writer);
    assert!(wait_readable(dialog.as_fd(), Duration::from_secs(2)).unwrap());
    assert_eq!(
        dialog.ready(false).unwrap().unwrap().required[0].key,
        "password"
    );
}

#[test]
fn dropping_dialog_terminates_the_owned_child() {
    let (dialog, _writer) = dialog();
    let child = PeerProcess::from_pid(dialog.child.0.id()).unwrap();
    drop(dialog);
    assert!(!child.is_alive());
}

#[test]
fn pending_secret_copies_from_helper() {
    let reply = b"[VPN Plugin UI]\nVersion=2\n[password]\nValue=synthetic-erasure-canary\\svalue\n";
    assert!(parse(reply, true).unwrap().values.is_empty());
    let fields = parse(reply, false).unwrap();
    assert_eq!(
        &*fields.values["password"],
        "synthetic-erasure-canary value"
    );
    assert!(parse(b"[password]\nValue=synthetic-erasure-canary", false).is_err());
}
