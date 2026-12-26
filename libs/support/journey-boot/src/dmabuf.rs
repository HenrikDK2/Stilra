//! Tier-2 case `dmabuf-rgba` (full suite only: needs `/dev/udmabuf`): a system-memory DMA-BUF
//! of AB24 pixels reaches the screen with its channels in order (a blue source must show blue,
//! not red). Skips, as the Python case did, where the host has no `/dev/udmabuf`; the Vulkan
//! export variant needs a render node the lavapipe sessions do not have.
//! Needs `cargo flow-build -p wm-flow-client --example flow-client`.

use crate::control::Frame;
use crate::host::Host;
use crate::proflogs::{Case, chord};
use crate::profperf::{options, session_with, wait_app};
use crate::profreport::need;
use crate::session::Desktop;
use std::fs;
use std::io;
use std::time::{Duration, Instant};

const KEY_F1: u32 = 59;
const KEY_SUPER: u32 = 125;
/// Blue as BGRx bytes.
const BLUE: [u8; 3] = [255, 0, 0];

pub const CASE: Case = Case {
    name: "dmabuf-rgba",
    doc: "docs/usage/display.md#updates-and-app-buffers",
    risk: "an AB24 DMA-BUF is imported with swapped red and blue channels",
    run,
};

fn blue_at_probe(frame: &Frame) -> bool {
    frame.bgr(100, 100) == Some(BLUE)
}

fn steps(desktop: &mut Desktop) -> io::Result<()> {
    chord(desktop.control(), &[KEY_SUPER, KEY_F1])?;
    wait_app(desktop, "dma-rgba")?;
    let deadline = Instant::now() + Duration::from_secs(15);

    while !blue_at_probe(&desktop.control().frame()?) {
        need(Instant::now() < deadline, || {
            "dma-rgba did not draw the expected blue".into()
        })?;
        desktop.control().advance_clock(8_000_000)?;
    }

    need(
        desktop
            .control()
            .windows()?
            .iter()
            .any(|w| w.app_id == "dma-rgba"),
        || "DMA client exited before observation".into(),
    )
}

// A read/write FIFO holds the flow client's blocking stdin read until sandbox teardown.
fn launch(program: &str, input: &str) -> String {
    format!("exec {program} 1 dma-rgba dma-rgba 0<>{input}")
}

pub fn available(name: &str) -> bool {
    name != CASE.name
        || stilra_test::needs(
            name,
            "udmabuf",
            stilra_test::needs::check::openable("/dev/udmabuf"),
        )
}

fn run(host: &Host, index: usize) -> io::Result<()> {
    let client = host.binaries.join("examples/flow-client");
    let config =
        "keybinds {\n Mod+F1 = spawn env VK_LOADER_LAYERS_DISABLE=* dma-probe\n}\n".to_owned();
    session_with(
        host,
        options("dmabuf-rgba", index, config),
        |desktop| {
            fs::copy(&client, desktop.dir.home.join("flow-client"))?;
            crate::fifo::Fifo::create(&desktop.dir.home.join("dma-input"))?;
            desktop.dir.shim(
                "dma-probe",
                &format!(
                    "#!/bin/sh\n{}\n",
                    launch("/home/journey/flow-client", "/home/journey/dma-input")
                ),
            )
        },
        steps,
    )
}

#[test]
fn client_input_remains_open_through_observation() {
    use std::io::BufRead;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;
    let root = stilra_test::Sandbox::new("dma-input");
    let script = root.join("probe");
    fs::write(
        &script,
        "#!/bin/sh\necho ready\nread -r line && echo \"$line\"\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();

    let fifo = crate::fifo::Fifo::create(&root.join("input")).unwrap();
    let mut child = stilra_test::KillOnDrop::spawn(
        Command::new("sh")
            .current_dir(root.path())
            .args(["-c", &launch("./probe", "input")])
            .stdout(std::process::Stdio::piped())
            .stdin(std::process::Stdio::null()),
    )
    .unwrap();
    let mut lines = std::io::BufReader::new(child.stdout.take().unwrap()).lines();
    assert_eq!(lines.next().unwrap().unwrap(), "ready");
    assert!(child.try_wait().unwrap().is_none());
    fifo.write("observed\n").unwrap();
    assert_eq!(lines.next().unwrap().unwrap(), "observed");
}
