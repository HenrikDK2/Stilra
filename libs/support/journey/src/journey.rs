//! One case: the in-process compositor, its clients and apps, input, waits, frames.
//!
//! Compositor state and raw input come from [`wm::testing::Control`], reached through
//! `Deref` to the [`Fixture`]: `journey.window("files")`, `journey.focused()`,
//! `journey.animation()`, `journey.input(Input::Button { .. })`. This type adds only
//! what a case needs on top: apps, waits, key combos and text, layers and shots.

use crate::{App, Frame, Meta, input, shot};
use std::{
    ops::{Deref, DerefMut},
    path::PathBuf,
    time::Duration,
};

use stilra_sys::event::wait_readable;
use wm::testing::{Control, Fixture, Input, LayerInfo};

/// Virtual time of quiet frames (no wakeup, no app CPU time) a single wait may
/// advance before the case fails. Counted in steps, not wall time, so load does not
/// fail a wait on a starved app; the case watchdog catches a wait that never goes
/// quiet.
const WAIT_LIMIT: Duration = Duration::from_secs(4);

/// Boot settings for one case.
pub struct Options {
    pub size: (i32, i32),
    pub refresh: u32,
    /// Compositor config text, appended to the harness default (animations off,
    /// unless the text has its own `animations` block).
    pub config: String,
    /// Compositor animations (fades, previews) on; off by default. Ignored when
    /// `config` has its own `animations` block.
    pub animations: bool,
    /// Headless outputs side by side, each `size` (`WM-1` leftmost).
    pub outputs: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: (1280, 800),
            refresh: 120,
            config: String::new(),
            animations: false,
            outputs: 1,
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
    /// The merged-case step in progress (see [`Journey::step`]); empty before the first.
    step: String,
}

impl Journey {
    pub(crate) fn boot(meta: &'static Meta, root: PathBuf, options: Options) -> Self {
        let frame = Duration::from_secs(1) / options.refresh;
        let fixture = Fixture::with_options(wm::testing::Options {
            size: options.size,
            refresh: options.refresh,
            outputs: options.outputs,
            config: if options.config.contains("animations {") {
                options.config
            } else {
                format!(
                    "animations {{\n enabled = {}\n}}\n{}",
                    if options.animations { "yes" } else { "no" },
                    options.config
                )
            },
        });

        Self {
            meta,
            fixture,
            apps: Vec::new(),
            root,
            frame,
            step: String::new(),
        }
    }

    /// Starts a named step of a case that merges several behaviours on one boot.
    /// The label is printed (nextest shows it with a failure) and named by every
    /// wait that fails, so a failure says which part broke.
    pub fn step(&mut self, label: &str) {
        self.step = format!("step '{label}': ");
        eprintln!("journey {}", self.step.trim_end_matches(": "));
    }

    /// The case's private root (HOME and the XDG directories live below it).
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// The case's private HOME.
    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    /// Starts app binary `exe` (use `env!("CARGO_BIN_EXE_<name>")`) as a client.
    pub fn launch(&mut self, exe: &str, args: &[&str]) -> usize {
        self.launch_env(exe, args, &[])
    }

    /// [`launch`](Self::launch) with extra environment variables for the app.
    pub fn launch_env(&mut self, exe: &str, args: &[&str], env: &[(&str, &str)]) -> usize {
        let app = App::spawn(&mut self.fixture, &self.root, exe, args, env, false);
        self.apps.push(app);

        self.apps.len() - 1
    }

    /// [`launch_env`](Self::launch_env) with a stdin pipe the case writes through
    /// [`App::send`].
    pub fn launch_piped(&mut self, exe: &str, args: &[&str], env: &[(&str, &str)]) -> usize {
        let app = App::spawn(&mut self.fixture, &self.root, exe, args, env, true);
        self.apps.push(app);

        self.apps.len() - 1
    }

    pub fn app(&mut self, index: usize) -> &mut App {
        &mut self.apps[index]
    }

    /// Freezes (`true`) or releases the apps' clocks. Apps otherwise read real time plus
    /// skips, so on a loaded machine their motion runs ahead of the stepped frames; frozen,
    /// only [`Self::frames`] moves it. A frozen app's timers fire only on such a skip.
    pub fn freeze_apps(&mut self, frozen: bool) {
        stilra_sys::vclock_control::freeze_shared(frozen).expect("freeze the apps' clocks");
    }

    /// Advances the virtual clock by whole frames; each returns idle-acknowledged.
    pub fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.fixture.advance(self.frame);
        }
    }

    /// Serves the compositor until `ready` holds. The clock stays frozen while a
    /// wakeup is ready (child processes are talking); when the compositor is idle it
    /// advances one frame, after at most one frame of real time, so child processes
    /// get the time they need. Fails after [`WAIT_LIMIT`] worth of quiet frames (no
    /// wakeup and no app CPU time: a starved app under load does not use up the
    /// budget), after three times that in all, or when an app exits while waited on.
    pub fn until(&mut self, what: &str, mut ready: impl FnMut(&mut Self) -> bool) {
        let (mut waited, mut total) = (Duration::ZERO, Duration::ZERO);
        let mut cpu = self.cpu_ticks();
        self.fixture.advance(Duration::ZERO);

        while !ready(self) {
            if let Some(app) = self
                .apps
                .iter_mut()
                .find_map(|app| (!app.retired && app.exited().is_some()).then_some(app))
            {
                panic!(
                    "{}waiting for {what}: app exited: {}",
                    self.step,
                    app.report()
                );
            }

            if waited > WAIT_LIMIT || total > 3 * WAIT_LIMIT {
                let apps: Vec<_> = self.apps.iter_mut().map(App::report).collect();
                let shot = self.shot("timeout");
                panic!(
                    "{}waiting for {what}: timed out after {waited:?} quiet, {total:?} in all; \
                     last frame {}\n{}",
                    self.step,
                    shot.display(),
                    apps.join("\n")
                );
            }

            let busy = !self.apps.is_empty()
                && wait_readable(self.fixture.wakeups(), self.frame).expect("wait for wakeups");
            let step = if busy { Duration::ZERO } else { self.frame };
            let used = self.cpu_ticks();

            if used == cpu {
                waited += step;
            }

            total += step;
            cpu = used;
            self.fixture.advance(step);
        }
    }

    /// One round with the clock frozen: waits up to one frame of real time for a
    /// wakeup, serves it, and returns whether there was one.
    pub fn serve(&mut self) -> bool {
        let busy = wait_readable(self.fixture.wakeups(), self.frame).expect("wait for wakeups");
        self.fixture.advance(Duration::ZERO);

        busy
    }

    /// CPU ticks used by all running apps, to see whether any made progress.
    fn cpu_ticks(&self) -> u64 {
        self.apps.iter().map(App::cpu_ticks).sum()
    }

    /// Serves the compositor with the clock frozen until `ready` holds or the apps
    /// stay silent for `rounds` waits of one frame each. Returns whether `ready` held.
    pub fn until_still(&mut self, rounds: u32, mut ready: impl FnMut(&mut Self) -> bool) -> bool {
        let mut waited = 0;
        self.fixture.advance(Duration::ZERO);

        while !ready(self) {
            if waited >= rounds {
                return false;
            }

            if !self.apps.is_empty() {
                wait_readable(self.fixture.wakeups(), self.frame).expect("wait for wakeups");
            }

            waited += 1;

            self.fixture.advance(Duration::ZERO);
        }

        true
    }

    /// Presses `combo` (the apps' close shortcut) and waits until every app still
    /// running has exited cleanly, so a merged case starts its next step on a bare
    /// compositor.
    pub fn close_apps(&mut self, combo: &str) {
        self.key(combo);

        for index in 0..self.apps.len() {
            if !self.apps[index].retired {
                let name = self.apps[index].name.clone();
                assert!(self.until_exit(index), "{name} exits cleanly on {combo}");
            }
        }
    }

    /// Waits until app `index` exits; returns whether it exited successfully.
    pub fn until_exit(&mut self, index: usize) -> bool {
        let name = self.apps[index].name.clone();
        let mut status = None;
        // Retired before the wait: its exit between this predicate and `until`'s crash
        // check is the awaited one, not a crash.
        self.apps[index].retired = true;
        self.until(&format!("{name} to exit"), |journey| {
            status = journey.apps[index].exited();
            status.is_some()
        });

        status.is_some_and(|status| status.success())
    }

    /// The mapped layer surface with `namespace`, if any.
    pub fn layer(&self, namespace: &str) -> Option<LayerInfo> {
        self.fixture
            .layers()
            .into_iter()
            .find(|layer| layer.namespace == namespace)
    }

    /// Presses and releases a combination such as `Super+t` or `Ctrl+2`, then settles.
    pub fn key(&mut self, combo: &str) {
        let (modifiers, key) = input::combo(combo);
        self.fixture.chord(&modifiers, key);
        self.fixture.advance(Duration::ZERO);
    }

    /// Types `text` key by key (US layout), settling after each key.
    pub fn text(&mut self, text: &str) {
        for c in text.chars() {
            let (shift, key) = input::character(c).unwrap_or_else(|| panic!("no key types {c:?}"));
            let modifiers: &[u32] = if shift { &[input::LEFTSHIFT] } else { &[] };
            self.fixture.chord(modifiers, key);
            self.fixture.advance(Duration::ZERO);
        }
    }

    /// One key transition (evdev code); leaves the clock where it is.
    pub fn send_key(&mut self, code: u32, down: bool) {
        self.fixture.input(Input::Key { code, down });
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
        let frame = self.fixture.frame();
        self.shot_frame(name, &frame)
    }

    /// Saves an already observed frame without reading the compositor output again.
    pub fn shot_frame(&self, name: &str, frame: &Frame) -> PathBuf {
        let path = shot::write(self.meta.name, name, frame);
        eprintln!("journey shot: {}", path.display());

        path
    }
}

impl Deref for Journey {
    type Target = Fixture;

    fn deref(&self) -> &Fixture {
        &self.fixture
    }
}

impl DerefMut for Journey {
    fn deref_mut(&mut self) -> &mut Fixture {
        &mut self.fixture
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
