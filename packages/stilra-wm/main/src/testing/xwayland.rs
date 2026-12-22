//! Real Xwayland for in-process cases, wired as `run::run` wires it: the display is
//! reserved and listened on, and the first X client's connection starts Xwayland on a
//! socket pair to the fixture's display. Socket, lock and authority live in the case's
//! private directory (the abstract socket name is that path too), so cases run
//! concurrently. Xwayland is a real process: the virtual clock does not pace it, so a
//! case serves its wakeups as they arrive with [`Fixture::wait_external`].

use super::{Control, Fixture, fixture::Result};
use crate::xwayland::{self as x, Server};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// Where an X client connects: the display's socket, its number and authority file.
#[derive(Clone, Debug)]
pub struct XDisplay {
    pub socket: PathBuf,
    pub number: u32,
    pub authority: PathBuf,
}

impl Fixture {
    /// Reserves an X display under `dir` (the case's private directory) and listens on
    /// it; Xwayland starts when the first X client connects, as in a session.
    pub fn listen_x11(&mut self, dir: &Path) -> XDisplay {
        let mut server = Server::reserve(dir, dir, true).expect("reserve an X display");
        server.listen(&self.poll).expect("listen on the X display");
        let number: u32 = server.display[1..].parse().expect("display number");
        let display = XDisplay {
            socket: dir.join(".X11-unix").join(format!("X{number}")),
            number,
            authority: server.authority().to_path_buf(),
        };

        self.xserver = Some(server);

        display
    }

    /// Blocks up to `wait` of real time for one wakeup, serves it, then settles at the
    /// current virtual time: what a case loops on while Xwayland or its clients work.
    pub fn wait_external(&mut self, wait: Duration) {
        let ms = i32::try_from(wait.as_millis()).unwrap_or(i32::MAX);

        if let Some(token) = self.poll.wait_timeout(ms).expect("wait for a wakeup") {
            self.serve(token).expect("serve the wakeup");
            self.after_wakeup().expect("finish the wakeup");
        }

        self.advance(Duration::ZERO);
    }
}

/// The pointer image the compositor shows now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub width: u32,
    pub height: u32,
    /// Pixels with any coverage.
    pub ink: usize,
    /// From a client cursor surface (Xwayland's `wl_pointer.set_cursor`), not the theme.
    pub client: bool,
    pub pixels: Vec<u32>,
}

/// `Xwayland` replacement for every later start in this process (a glamor that fails).
static GLAMOR_STUB: OnceLock<PathBuf> = OnceLock::new();

/// The program Xwayland starts as, while a case replaces it.
pub(crate) fn glamor_stub() -> Option<&'static Path> {
    GLAMOR_STUB.get().map(PathBuf::as_path)
}

/// A mapped X11 window: app id (the X class), rect and workspace.
pub type XWindow = (Option<String>, Option<[i32; 4]>, Option<usize>);

impl Fixture {
    pub fn sprite(&self) -> Sprite {
        let cursor = &self.state.pointer.cursor;
        let image = cursor.image();

        Sprite {
            width: image.width,
            height: image.height,
            ink: image
                .pixels
                .iter()
                .filter(|pixel| *pixel >> 24 != 0)
                .count(),
            client: cursor.source.is_some(),
            pixels: image.pixels.clone(),
        }
    }

    /// Mapped X11 windows (not in `windows()`, which lists Wayland toplevels): app id
    /// (the X class), rect and workspace.
    pub fn x_windows(&self) -> Vec<XWindow> {
        let state = &self.state;

        state
            .surfaces
            .iter()
            .filter(|surface| surface.x.window.is_some() && surface.mapped)
            .map(|surface| {
                let rect = surface.rect.map(|r| [r.x, r.y, r.w, r.h]);
                let workspace = state.model.workspace_of(surface.id);

                (surface.window.app_id.clone(), rect, workspace)
            })
            .collect()
    }

    /// Starts Xwayland as `program` with the glamor path forced, as the journey runner's
    /// `WM_TEST_XWAYLAND_GLAMOR` and PATH stand-in do; once per process.
    pub fn force_glamor(&mut self, program: &Path) {
        GLAMOR_STUB
            .set(program.to_path_buf())
            .expect("one glamor stub per process");
    }
}

/// Serves an Xwayland token; false for every other token.
pub(super) fn serve(fixture: &mut Fixture, token: u64) -> Result<bool> {
    let Some(server) = fixture.xserver.as_mut() else {
        return Ok(false);
    };

    match token {
        x::LISTENER => {
            let signals = &fixture.state.session.programs.signals;

            let launch = x::launch();

            if let Err(error) = server.start(
                &fixture.poll,
                signals,
                &mut fixture.display.handle(),
                &launch,
            ) {
                stilra_log::warn!("app", "Xwayland startup failed: {error}");
                server.reject_pending();
            }
        }
        x::READY => server.ready(&mut fixture.state, &fixture.poll)?,
        token if token == x::WIRE || token >= x::TRANSFER => {}
        _ => return Ok(false),
    }

    Ok(true)
}

/// The product loop's per-wakeup Xwayland step, plus the reap a SIGCHLD triggers there.
pub(super) fn update(fixture: &mut Fixture, token: u64) -> Result<()> {
    if let Some(server) = fixture.xserver.as_mut() {
        server.update(&mut fixture.state, &fixture.poll, token)?;
        server.reap(&mut fixture.state, &fixture.poll)?;
    }

    Ok(())
}
