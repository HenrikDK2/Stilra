//! One case: the compositor, its clients and apps, input, waits, frames.
//!
//! Compositor state and raw input come from [`Control`], reached through `Deref` to the
//! compositor (the [`Remote`] `journey-wm` process for app cases, wm's in-process fixture
//! for wm's own): `journey.window("files")`, `journey.focused()`, `journey.animation()`,
//! `journey.input(Input::Button { .. })`. This type adds only what a case needs on top:
//! apps, waits, key combos and text, layers and shots.

mod settle;

/// Real time without a wakeup, CPU use or a running thread that makes the apps quiet. A round
/// that waited a whole frame spent a quarter of all journey time confirming silence.
const QUIET: Duration = Duration::from_millis(2);

use crate::{
    App, Frame, Meta, activity::Activity, desktop, desktop::Desktop, input, remote::Remote, shot,
};
use std::{
    ops::{Deref, DerefMut},
    path::PathBuf,
    time::Duration,
};

use stilra_sys::event::wait_readable;
use stilra_wm_control::{Compositor, Input, LayerInfo};

// A wait fails after the wait limit of quiet frames (no wakeup, no app CPU time),
// `crate::limits::wait`. Counted in steps, not wall time, so load does not fail a wait
// on a starved app; the case watchdog catches a wait that never goes quiet.
use crate::limits::wait as wait_limit;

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
    /// The desktop around the case: the default config and the standard wallpaper, unless
    /// the case opts out with a reason (see [`Desktop`]).
    pub desktop: Desktop,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: (1280, 800),
            refresh: 120,
            config: String::new(),
            animations: false,
            outputs: 1,
            desktop: Desktop::Standard,
        }
    }
}

/// The running case, handed to the case body by [`run`](crate::run).
pub struct Journey<C: Compositor = Remote> {
    pub meta: &'static Meta,
    fixture: C,
    apps: Vec<App>,
    /// The standard desktop's wallpaper, kept apart so a case's app indices stay its own.
    wallpaper: Option<App>,
    root: PathBuf,
    /// One output refresh: what an idle wait advances the clock by.
    frame: Duration,
    /// The merged-case step in progress (see [`Journey::step`]); empty before the first.
    step: String,
    /// App threads that kept the last wait from going quiet, for failure messages.
    busy: Vec<String>,
}

impl<C: Compositor> Journey<C> {
    pub(crate) fn boot(meta: &'static Meta, root: PathBuf, options: Options) -> Self {
        let frame = Duration::from_secs(1) / options.refresh;
        let standard = options.desktop.standard();
        let case_config = options.desktop.config(&options.config);
        let fixture = C::boot(stilra_wm_control::Options {
            size: options.size,
            refresh: options.refresh,
            outputs: options.outputs,
            config: if case_config.contains("animations {") {
                case_config
            } else {
                format!(
                    "animations {{\n enabled = {}\n}}\n{case_config}",
                    if options.animations { "yes" } else { "no" },
                )
            },
        });
        // Apps read virtual time from boot: real time a slow machine spends on their work
        // never moves their deadlines; only the harness's settled frame skips do.
        stilra_sys::vclock_control::freeze_shared(true).expect("freeze the apps' clocks");

        let mut journey = Self {
            meta,
            fixture,
            apps: Vec::new(),
            wallpaper: None,
            root,
            frame,
            step: String::new(),
            busy: Vec::new(),
        };

        if standard {
            journey.start_wallpaper();
        }

        journey
    }

    /// Starts the real wallpaper app on the standard config and waits for its surface, so
    /// every case begins on the desktop the owner sees.
    fn start_wallpaper(&mut self) {
        let exe = desktop::wallpaper_binary();
        let config = desktop::wallpaper_config(&self.root);
        let config = config.to_str().expect("utf-8 config path");
        let app = App::spawn(
            &mut self.fixture,
            &self.root,
            exe.to_str().expect("utf-8 path"),
            &["--config", config],
            &[],
            false,
        );
        // Waited on like any app, so the clock holds while it loads, then set apart.
        self.apps.push(app);
        self.until("the standard wallpaper to map", |journey| {
            journey.layer("wallpaper").is_some()
        });
        self.settle();
        self.wallpaper = self.apps.pop();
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

    /// Freezes (`true`, the state from boot) or releases the apps' clocks. Released, apps
    /// read real time plus skips, so on a loaded machine their motion and deadlines run
    /// ahead of the stepped frames; frozen, only skips move it and timers fire only then.
    pub fn freeze_apps(&mut self, frozen: bool) {
        stilra_sys::vclock_control::freeze_shared(frozen).expect("freeze the apps' clocks");
    }

    /// Advances the virtual clock by whole frames, each only once the apps have settled
    /// ([`Self::settle`]), so a slow app never sees its deadlines pass mid-work.
    pub fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.settle();
            self.fixture.advance(self.frame);
        }
    }

    /// [`Self::frames`] without the settle: for motion cases whose app animates across
    /// the stepped frames and so never goes quiet. `reason` as for
    /// [`Self::frame_unsettled`]; `check-unsettled` keeps callers allowlisted.
    pub fn frames_unsettled(&mut self, reason: &str, count: u32) {
        assert!(!reason.trim().is_empty(), "frames_unsettled needs a reason");
        for _ in 0..count {
            self.fixture.advance(self.frame);
        }
    }

    /// Serves the compositor until `ready` holds. The clock stays frozen while a
    /// wakeup is ready (child processes are talking) or while an app's process tree is
    /// still working (a thread runs, or used CPU during the last [`QUIET`] of real time):
    /// it advances one frame only once everything is idle, so an app's deadlines never
    /// overtake work in flight however slow the machine. Fails after [`WAIT_LIMIT`]
    /// worth of quiet frames (no wakeup and no app CPU time: a starved app under load
    /// does not use up the budget), after three times that in all (frames held for a
    /// working app count too), or when an app exits while waited on. Limits scale with
    /// `STILRA_JOURNEY_TIMEOUT_SCALE` ([`crate::limits`]).
    pub fn until(&mut self, what: &str, mut ready: impl FnMut(&mut Self) -> bool) {
        let (mut waited, mut total) = (Duration::ZERO, Duration::ZERO);
        let limit = wait_limit();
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

            if waited > limit || total > 3 * limit {
                let apps: Vec<_> = self.apps.iter_mut().map(App::report).collect();
                let frame = self.fixture.frame();
                let shot = self.shot_frame("timeout", &frame);
                panic!(
                    "{}waiting for {what}: timed out after {waited:?} quiet, {total:?} in all; \
                     still busy: {:?}; last frame {}\n{}",
                    self.step,
                    self.busy,
                    shot.display(),
                    apps.join("\n")
                );
            }

            let before = self.activity();
            let busy = !self.apps.is_empty()
                && wait_readable(self.fixture.wakeups(), QUIET).expect("wait for wakeups");
            let now = self.activity();
            let working = before.busy_since(&now);
            self.busy = before.busy_threads(&now);
            let step = if busy || working {
                Duration::ZERO
            } else {
                self.frame
            };

            if !working {
                waited += step;
            }

            // Real time for a working app, so a loaded machine gets as long as before.
            total += if working { QUIET } else { step };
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

    /// What all apps' process trees are doing now.
    pub fn activity(&self) -> Activity {
        self.apps
            .iter()
            .map(App::activity)
            .fold(Activity::default(), Activity::join)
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

    /// Writes the current frame to `<target>/journey-shots/<case>/<name>.png`.
    pub fn shot(&mut self, name: &str) -> PathBuf {
        let frame = self.frame();
        self.shot_frame(name, &frame)
    }

    /// Saves an already observed frame without reading the compositor output again.
    pub fn shot_frame(&self, name: &str, frame: &Frame) -> PathBuf {
        let path = shot::write(self.meta.name, name, frame);
        eprintln!("journey shot: {}", path.display());

        path
    }
}

impl<C: Compositor> Deref for Journey<C> {
    type Target = C;

    fn deref(&self) -> &C {
        &self.fixture
    }
}

impl<C: Compositor> DerefMut for Journey<C> {
    fn deref_mut(&mut self) -> &mut C {
        &mut self.fixture
    }
}

impl<C: Compositor> Drop for Journey<C> {
    fn drop(&mut self) {
        self.apps.clear();
        self.wallpaper = None;

        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}
