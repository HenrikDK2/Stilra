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
    let at = 100 * frame.stride as usize + 100 * 4;

    frame.pixels.get(at..at + 3) == Some(&BLUE[..])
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

    Ok(())
}

fn run(host: &Host, index: usize) -> io::Result<()> {
    if !stilra_test::needs(
        "dmabuf-rgba",
        "udmabuf",
        stilra_test::needs::check::exists("/dev/udmabuf"),
    ) {
        return Ok(());
    }

    let client = host.binaries.join("examples/flow-client");
    let config = "keybinds {\n Mod+F1 = spawn env VK_LOADER_LAYERS_DISABLE=* \
                  /home/journey/flow-client 1 dma-rgba dma-rgba\n}\n"
        .to_owned();

    session_with(
        host,
        options("dmabuf-rgba", index, config),
        |desktop| fs::copy(&client, desktop.dir.home.join("flow-client")).map(drop),
        steps,
    )
}
