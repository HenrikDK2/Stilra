mod bisect;
mod capture;
mod dump;
mod evidence;
pub(crate) mod issue;
mod memory;
pub(crate) mod motion;
pub(crate) mod pixels;
pub(crate) use wm_session::report;
mod session;
pub(crate) mod storage;
pub(crate) mod surfaces;

pub(crate) use capture::Capture;
use wm_profile_report::{frames, offload, private, retention, trim};

use crate::State;
use std::{
    fs, io,
    os::fd::AsFd,
    path::{Path, PathBuf},
};

use stilra_sys::event::Poll;
use stilra_trace::profile;

pub(crate) const TOKEN: u64 = (1 << 57) + 2;
pub(crate) const BISECT_TIMER: u64 = TOKEN + 1;
/// The on-demand capture window ends on the bisect token: one `expire_bisect` arm serves both.
const WINDOW_TIMER: u64 = BISECT_TIMER;
const WINDOW_NS: u64 = 30_000_000_000;

/// `STILRA_PROFILE=1`: the whole session is recorded and the profile key saves it.
static SESSION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) use wm_profile_probe::app_ids::remember as remember_app_id;

fn remember_live_app_ids(state: &State) {
    if profile::enabled() {
        for surface in &state.surfaces {
            let namespace = surface.layer_namespace.as_str();
            let fallback = (!namespace.is_empty()).then_some(namespace);
            let name = surface.app_id.as_deref().or(fallback);
            remember_app_id(surface.id, name);
        }
    }
}

use evidence::{start_recording, stop_recording};

pub(crate) struct Control {
    socket: profile::Endpoint,
    path: PathBuf,
    headless: bool,
    test_stall_ns: Option<u64>,
    bisect: bisect::Bisect,
    /// Start (monotonic ns) of the running on-demand capture, which `window_timer` ends.
    window: Option<u64>,
    window_timer: stilra_sys::event::Timer,
}

impl Control {
    pub(crate) fn new(
        runtime: &Path,
        name: &str,
        state: &State,
        restricted: bool,
        backend: &str,
    ) -> io::Result<Option<Self>> {
        if restricted {
            return Ok(None);
        }

        let path = runtime.join(format!("{name}.profile"));

        // The Wayland listener already holds the session lock for this name.
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }

        let poll: &Poll = &state.dma_poll;
        let socket = profile::Endpoint::bind(path.clone())?;
        profile::resources::set_component_socket(path.clone());
        evidence::name_wakeups();
        let control = Self {
            socket,
            path,
            headless: backend == "headless",
            test_stall_ns: None,
            bisect: bisect::Bisect::new(poll)?,
            window: None,
            window_timer: stilra_sys::event::Timer::registered(poll, WINDOW_TIMER)?,
        };

        poll.watch(control.socket.as_fd(), TOKEN)?;
        Ok(Some(control))
    }

    pub(crate) fn startup(restricted: bool) {
        // The heap sampler runs only while profiling (or when its own variable asks for it), so
        // ordinary sessions keep no sample tables.
        let session = std::env::var("STILRA_PROFILE").as_deref() == Ok("1");

        if session || std::env::var_os("STILRA_HEAP_SAMPLE_KIB").is_some() {
            stilra_sys_profiling::heap_profile::enable_from_env();
        }

        if restricted {
            return;
        }

        profile::register_control_thread(retention::priority);

        if session {
            SESSION.store(true, std::sync::atomic::Ordering::Relaxed);
            start_recording();
        }
    }

    pub(crate) fn dispatch(&mut self, state: &mut State, config: Option<&Path>) -> io::Result<()> {
        let Self {
            socket,
            path,
            headless,
            test_stall_ns,
            bisect,
            ..
        } = self;
        socket.dispatch_deferred(|command, replier| {
            if command.starts_with("memory-stats ") {
                memory::start_stats(command, state, replier)?;
                return Ok(None);
            }
            if let Some(case) = command.strip_prefix("bisect ") {
                return bisect
                    .apply(case, config, state)
                    .map(|reply| Some(reply.to_owned()));
            }

            if command == "restore" {
                bisect.restore(state)?;
                return Ok(Some("ok".into()));
            }

            if let Some(message) = command.strip_prefix("notice ") {
                notify(state, message);
                return Ok(Some("ok".into()));
            }

            if command == "dump" || command.starts_with("dump ") || command.starts_with("rolling ")
            {
                // The files are written by a worker, which sends the reply when they exist.
                if !command.starts_with("rolling ") {
                    *test_stall_ns = None;
                }

                let directory = dump::start_dump(command, state, replier)?;

                let forwarded = if command == "dump" {
                    format!("dump {}", directory.display())
                } else {
                    command.to_owned()
                };
                let _ = profile::forward_components(path, &forwarded);

                return Ok(None);
            }

            let reply = run_command(command, state, *headless, test_stall_ns)?;

            if matches!(command, "start" | "stop" | "memory") {
                let _ = profile::forward_components(path, command);
            }

            Ok(Some(reply))
        })
    }

    /// A profile timer fired: the 30 s capture window and/or the bisect restore.
    pub(crate) fn expire_bisect(&mut self, state: &mut State) -> io::Result<()> {
        if self.window_timer.consume().is_ok()
            && let Some(started) = self.window.take()
        {
            self.save_window(state, started);
        }

        self.bisect.expire(state)
    }

    pub(crate) fn flush_captures(control: Option<&Self>, state: &mut State) {
        if control.is_some() {
            evidence::publish_clients(state);
            Capture::flush(state);
        }
    }

    pub(crate) fn apply_toggle(control: Option<&mut Self>, state: &mut State) {
        if state.profile_capture.take_toggle()
            && let Some(control) = control
        {
            control.toggle(state);
        }
    }

    /// The profile key. With `STILRA_PROFILE=1` the session is already recording: save all of
    /// it. Otherwise record the next 30 s; pressing again saves early.
    fn toggle(&mut self, state: &mut State) {
        state.profile_capture.reset_misses();

        if SESSION.load(std::sync::atomic::Ordering::Relaxed) {
            remember_live_app_ids(state);
            state.profile_capture.request_save(0, false);
            notify(state, "Saving the whole-session profile…");
        } else if let Some(started) = self.window.take() {
            let _ = self.window_timer.set(0);
            self.save_window(state, started);
        } else {
            wm_profile_probe::app_ids::clear();
            stilra_sys_profiling::heap_profile::enable_from_env();
            start_recording();
            let _ = profile::forward_components(&self.path, "start");
            self.window = Some(stilra_sys::time::monotonic_ns());

            if let Err(error) = self.window_timer.set(WINDOW_NS) {
                stilra_log::warn!("profile", "capture window timer: {error}");
            }

            notify(
                state,
                "Profiling for 30 s… press the profile key again to stop and save",
            );
        }
    }

    fn save_window(&mut self, state: &mut State, started: u64) {
        remember_live_app_ids(state);
        // `stilra-profile _rolling … stop` stops recording once the files are written.
        state.profile_capture.request_save(started, true);
        notify(state, "Profile captured, saving…");
    }

    pub(crate) fn stall_next_frame(control: Option<&mut Self>, state: &mut State) {
        if !state.dirty.is_empty()
            && let Some(ns) = control.and_then(|control| control.test_stall_ns.take())
        {
            let _span = profile::span!("compose-test-stall");
            std::thread::sleep(std::time::Duration::from_nanos(ns));
            let now = stilra_sys::time::monotonic_ns();
            let period = state
                .outputs
                .first()
                .map_or(0, |head| head.refresh_period_ns());
            state.profile_capture.frame(now, ns, period, ns > period);
        }
    }
}

/// The profiler's only user feedback: a desktop notification through the session's notification
/// daemon, and the wm log, which keeps the message when `notify-send` cannot run. Never a banner:
/// a banner makes every frame CPU-composed while it shows.
fn notify(state: &mut State, message: &str) {
    announce(state, "profile", "Profile", message);
}

fn announce(state: &mut State, category: &str, title: &str, message: &str) {
    stilra_log::info!(category, "{message}");
    let command = ["notify-send", "-a", "Stilra", "-t", "5000", title, message];
    if let Err(error) = state.programs.run_session(&command) {
        stilra_log::warn!(category, "notify-send unavailable ({error}): {message}");
    }
}

fn run_command(
    command: &str,
    state: &mut State,
    headless: bool,
    test_stall_ns: &mut Option<u64>,
) -> io::Result<String> {
    match command {
        "status" => {}
        "memory" => {
            memory::sample(state);
        }
        "trim" => return trim::run(),
        "active" => {
            return Ok(if profile::enabled() {
                "ok on"
            } else {
                "ok off"
            }
            .into());
        }
        "start" => {
            state.profile_capture.reset_misses();
            wm_profile_probe::app_ids::clear();
            stilra_sys_profiling::heap_profile::enable_from_env();
            start_recording();
            *test_stall_ns = headless.then(capture::test_stall).flatten();
        }
        "stop" => {
            remember_live_app_ids(state);
            stop_recording();
            *test_stall_ns = None;
        }
        command if command.starts_with("marker ") && profile::enabled() => {
            let phase: u64 = command[7..].parse().map_err(io::Error::other)?;
            capture::test_lanes(headless, phase);
            stilra_trace::profile::instant!("profile-marker", [phase, 0, 0, 0]);
        }
        _ => {
            return Err(io::Error::other(
                "expected start, stop, trim or dump [directory]",
            ));
        }
    }

    Ok(String::from("ok"))
}
