//! Launching a desktop entry like a panel does: the child sees its file, token and own session.

use std::fs;
use stilra_desktop::{DesktopEntry, Locale};
use stilra_test::Sandbox;

/// Exits 0 only when the child got the file argument, the token, a closed stdin and is its own
/// session leader (field 6 of `/proc/self/stat` is the session ID).
const CHECK: &str = r#"
[ "$1" = /tmp/notes.md ] || exit 1
[ "$XDG_ACTIVATION_TOKEN" = tok ] || exit 2
[ "$DESKTOP_STARTUP_ID" = tok ] || exit 3
[ -z "$WAYLAND_SOCKET" ] || exit 4
read -r line && exit 5
set -- $(cut -d')' -f2 /proc/self/stat)
[ "$4" = "$$" ] || exit 6
"#;

#[test]
fn entry_launches_detached_with_file_and_token() {
    let sandbox = Sandbox::new("stilra-desktop-launch");
    let script = sandbox.join("check.sh");

    fs::write(&script, CHECK).unwrap();

    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Check\nExec=sh {} %f\n",
        script.display()
    );
    let entry = DesktopEntry::parse("check", &text, &Locale::default()).unwrap();

    let mut launch = entry
        .launch(&["/tmp/notes.md"])
        .unwrap()
        .detached()
        .activation_token("tok");

    let status = launch.spawn().unwrap().wait().unwrap();

    assert!(status.success(), "child exited with {status}");
}
