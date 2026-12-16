//! Tier-2 case `firefox` (full suite only: a real browser): an offline kiosk Firefox maps its
//! local page and the compositor shows the page colour, not black. Protects the shm/dmabuf
//! presentation path of a real GTK-less toolkit client that no fake client reproduces.

use crate::control::Frame;
use crate::host::Host;
use crate::proflogs::{Case, chord};
use crate::profperf::{options, session_with, wait_app_matching};
use crate::profreport::need;
use crate::session::Desktop;
use std::fs;
use std::io;
use std::time::{Duration, Instant};

const KEY_F1: u32 = 59;
const KEY_SUPER: u32 = 125;
/// The page background `#25a041` as the frame's BGRx bytes at its probe point.
const PAGE: [u8; 3] = [0x41, 0xa0, 0x25];
const WAIT: Duration = Duration::from_secs(25);

pub const CASE: Case = Case {
    name: "firefox",
    doc: "docs/usage/display.md#updates-and-app-buffers",
    risk: "a real Firefox maps but its content stays black or misses the page colour (shm \
           buffer presentation, damage or colour path broken for a browser)",
    run,
};

fn page_visible(frame: &Frame) -> bool {
    let at = 405 * frame.stride as usize + 405 * 4;

    frame.pixels.get(at..at + 3) == Some(&PAGE[..])
}

fn prepare(desktop: &Desktop) -> io::Result<()> {
    let home = &desktop.dir.home;
    let profile = home.join("firefox-profile");
    fs::create_dir_all(&profile)?;
    fs::write(
        home.join("journey.html"),
        "<body style=\"background:#25a041\"><h1>Journey</h1></body>",
    )?;

    // The headless session renders with Vulkan on lavapipe: Firefox composites in software.
    fs::write(
        profile.join("user.js"),
        "user_pref(\"browser.aboutwelcome.enabled\", false);\n\
         user_pref(\"browser.shell.checkDefaultBrowser\", false);\n\
         user_pref(\"security.sandbox.warn_unprivileged_namespaces\", false);\n\
         user_pref(\"gfx.webrender.software\", true);\n",
    )
}

fn steps(desktop: &mut Desktop) -> io::Result<()> {
    chord(desktop.control(), &[KEY_SUPER, KEY_F1])?;
    wait_app_matching(desktop, WAIT, |app_id| {
        app_id.to_ascii_lowercase().contains("firefox")
    })?;
    let deadline = Instant::now() + WAIT;
    let mut seen = Vec::new();

    loop {
        let frame = desktop.control().frame()?;

        if page_visible(&frame) {
            return Ok(());
        }

        let at = 405 * frame.stride as usize + 405 * 4;
        let pixel = frame.pixels.get(at..at + 3).map(<[u8]>::to_vec);

        if seen.last() != Some(&pixel) {
            seen.push(pixel);
        }

        need(Instant::now() < deadline, || {
            let tail = &seen[seen.len().saturating_sub(8)..];
            format!("Firefox mapped but content stayed black or missed the page colour: {tail:?}")
        })?;
        desktop.control().advance_clock(8_000_000)?;
    }
}

fn run(host: &Host, index: usize) -> io::Result<()> {
    let config = "keybinds {\n Mod+F1 = spawn env MOZ_DISABLE_CONTENT_SANDBOX=1 \
                  MOZ_DISABLE_RDD_SANDBOX=1 MOZ_DISABLE_SOCKET_PROCESS_SANDBOX=1 \
                  MOZ_DISABLE_GMP_SANDBOX=1 firefox --offline --no-remote --kiosk \
                  --profile /home/journey/firefox-profile file:///home/journey/journey.html\n}\n"
        .to_owned();
    session_with(host, options("firefox", index, config), prepare, steps)
}
