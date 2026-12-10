//! One case: the in-process compositor, its clients and apps, input, waits, frames.

use crate::{App, Frame, Meta, input, shot, wait};
use std::{path::PathBuf, time::Duration};

use wm::testing::{ClientId, Fixture, LayerInfo, WindowInfo};

/// Virtual time a single wait may advance before the case fails. An idle wait
/// advances at most one frame per frame of real time, so this also bounds the wall
/// time of a wait on apps; the case watchdog catches a wait that never goes idle.
const WAIT_LIMIT: Duration = Duration::from_secs(4);

/// Boot settings for one case.
pub struct Options {
    pub size: (i32, i32),
    pub refresh: u32,
    /// Compositor config text, appended to the harness default (animations off).
    pub config: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: (1280, 800),
            refresh: 120,
            config: String::new(),
        }
    }
}

/// The running case, handed to the case body by [`run`](crate::run).
pub struct Journey {
    pub meta: &'static Meta,
    fixture: Fixture,
    apps: Vec<App>,
    root: PathBuf,
    /// One output refresh: what an idle wait advances the clock by.
    frame: Duration,
    /// Input timestamp in milliseconds, advanced per event.
    time_ms: u32,
}

impl Journey {
    pub(crate) fn boot(meta: &'static Meta, root: PathBuf, options: Options) -> Self {
        let frame = Duration::from_secs(1) / options.refresh;
        let fixture = Fixture::with_options(wm::testing::Options {
            size: options.size,
            refresh: options.refresh,
            config: format!("animations {{\n enabled = no\n}}\n{}", options.config),
        });

        Self {
            meta,
            fixture,
            apps: Vec::new(),
            root,
            frame,
            time_ms: 1_000,
        }
    }

    /// The compositor fixture, for queries and in-process test clients.
    pub fn fixture(&mut self) -> &mut Fixture {
        &mut self.fixture
    }

    /// The case's private HOME.
    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    /// An in-process test client (`Fixture::add_client`).
    pub fn client(&mut self) -> ClientId {
        self.fixture.add_client()
    }

    /// Starts app binary `exe` (use `env!("CARGO_BIN_EXE_<name>")`) as a client.
    pub fn launch(&mut self, exe: &str, args: &[&str]) -> usize {
        let app = App::spawn(&mut self.fixture, &self.root, exe, args);
        self.apps.push(app);

        self.apps.len() - 1
    }

    pub fn app(&mut self, index: usize) -> &mut App {
        &mut self.apps[index]
    }

    /// Advances the virtual clock by whole frames, serving everything in between.
    pub fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.fixture.step(self.frame);
        }
    }

    /// Serves the compositor until `ready` holds. Ready wakeups are served at once;
    /// while nothing is ready the clock advances one frame per frame of real time,
    /// so child processes get the time they need. Fails after [`WAIT_LIMIT`] of
    /// virtual time, or when an app exits while waited on.
    pub fn until(&mut self, what: &str, mut ready: impl FnMut(&mut Self) -> bool) {
        let mut waited = Duration::ZERO;
        self.fixture.step(Duration::ZERO);

        while !ready(self) {
            if let Some(app) = self
                .apps
                .iter_mut()
                .find_map(|app| app.exited().is_some().then_some(app))
            {
                panic!("waiting for {what}: app exited: {}", app.report());
            }

            if waited > WAIT_LIMIT {
                let apps: Vec<_> = self.apps.iter_mut().map(App::report).collect();
                let shot = self.shot("timeout");
                panic!(
                    "waiting for {what}: timed out after {WAIT_LIMIT:?}; last frame {}\n{}",
                    shot.display(),
                    apps.join("\n")
                );
            }

            let busy = !self.apps.is_empty()
                && wait::readable(self.fixture.wakeups(), self.frame).expect("wait for wakeups");
            let step = if busy { Duration::ZERO } else { self.frame };
            waited += step;
            self.fixture.step(step);
        }
    }

    /// Waits until app `index` exits; returns whether it exited successfully.
    pub fn until_exit(&mut self, index: usize) -> bool {
        let name = self.apps[index].name.clone();
        let mut status = None;
        self.until(&format!("{name} to exit"), |journey| {
            status = journey.apps[index].exited();
            status.is_some()
        });

        status.is_some_and(|status| status.success())
    }

    pub fn windows(&self) -> Vec<WindowInfo> {
        self.fixture.windows()
    }

    pub fn window(&self, app_id: &str) -> WindowInfo {
        self.fixture.window(app_id)
    }

    /// The mapped layer surface with `namespace`, if any.
    pub fn layer(&self, namespace: &str) -> Option<LayerInfo> {
        self.fixture
            .layers()
            .into_iter()
            .find(|layer| layer.namespace == namespace)
    }

    /// Presses and releases a combination such as `Super+t` or `Ctrl+2`.
    pub fn key(&mut self, combo: &str) {
        let (modifiers, key) = input::combo(combo);
        self.chord(&modifiers, key);
    }

    /// Types `text` key by key (US layout).
    pub fn text(&mut self, text: &str) {
        for c in text.chars() {
            let (shift, key) = input::character(c).unwrap_or_else(|| panic!("no key types {c:?}"));

            let modifiers = if shift {
                vec![input::LEFTSHIFT]
            } else {
                vec![]
            };
            self.chord(&modifiers, key);
        }
    }

    fn chord(&mut self, modifiers: &[u32], key: u32) {
        for &modifier in modifiers {
            self.send_key(modifier, true);
        }

        self.send_key(key, true);
        self.send_key(key, false);

        for &modifier in modifiers.iter().rev() {
            self.send_key(modifier, false);
        }

        self.fixture.step(Duration::ZERO);
    }

    /// One key transition; leaves the clock where it is.
    pub fn send_key(&mut self, key: u32, down: bool) {
        self.time_ms += 1;
        self.fixture.key(self.time_ms, key, down);
    }

    /// Absolute pointer motion to output pixel `at`.
    pub fn pointer_to(&mut self, at: (f64, f64)) {
        self.time_ms += 1;
        self.fixture.pointer_to(self.time_ms, at);
    }

    pub fn button(&mut self, button: u32, down: bool) {
        self.time_ms += 1;
        self.fixture.button(self.time_ms, button, down);
    }

    /// The latest presented frame, read from memory.
    pub fn frame(&mut self) -> Frame {
        self.fixture.frame()
    }

    /// Serves until a presented frame satisfies `ready`, and returns it.
    pub fn until_frame(&mut self, what: &str, mut ready: impl FnMut(&Frame) -> bool) -> Frame {
        let mut found = None;
        self.until(what, |journey| {
            let frame = journey.frame();
            let done = ready(&frame);
            found = done.then_some(frame);
            done
        });

        found.expect("the matching frame")
    }

    /// Writes the current frame to `<target>/journey-shots/<case>/<name>.png`.
    pub fn shot(&mut self, name: &str) -> PathBuf {
        let frame = self.frame();
        let path = shot::write(self.meta.name, name, &frame);
        eprintln!("journey shot: {}", path.display());

        path
    }
}

impl Drop for Journey {
    fn drop(&mut self) {
        self.apps.clear();

        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}
