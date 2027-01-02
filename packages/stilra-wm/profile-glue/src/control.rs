//! The compositor's side of the profiler control socket: recording, dumps, the profile key and
//! the notifications about them. The settings bisect is the caller's: it reloads the config.
use crate::capture;
use crate::evidence;
use crate::{issue, timed::timed_command};
use wm_profile_report_api::trim;

use std::{
    fs, io,
    os::fd::AsFd,
    path::{Path, PathBuf},
};
use wm_state::State;

use stilra_sys::event::Poll;
use stilra_trace::profile;

pub const TOKEN: u64 = (1 << 57) + 2;
pub const BISECT_TIMER: u64 = TOKEN + 1;

/// `STILRA_PROFILE=1`: the whole session is recorded and the profile key saves it.
static SESSION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub use wm_profile_probe::app_ids::remember as remember_app_id;

pub fn remember_live_app_ids(state: &State) {
    if profile::enabled() {
        for surface in &state.surfaces {
            let namespace = surface.layer_shell.namespace.as_str();
            let fallback = (!namespace.is_empty()).then_some(namespace);
            let name = surface.window.app_id.as_deref().or(fallback);
            remember_app_id(surface.id, name);
        }
    }
}

/// What the control socket needs from the composition root: the settings bisect, which reloads the
/// config and owns the [`BISECT_TIMER`] wake, and the report writers.
pub trait Host: Sized {
    /// Which threads keep their trace rings when memory runs short.
    const RETENTION: fn(&str) -> bool;
    fn new(poll: &Poll) -> io::Result<Self>;
    /// `bisect CASE`: switch one setting off and answer what happened.
    fn bisect(
        &mut self,
        case: &str,
        config: Option<&Path>,
        state: &mut State,
    ) -> io::Result<&'static str>;
    fn restore(&mut self, state: &mut State) -> io::Result<()>;
    /// The bisect timer fired.
    fn expire(&mut self, state: &mut State) -> io::Result<()>;
    fn start_recording();
    fn stop_recording();
    fn sample_memory(state: &State);
    fn memory_stats(command: &str, state: &State, replier: profile::Replier) -> io::Result<()>;
    /// `dump` and `rolling`: the reply is sent when the files exist.
    fn dump(command: &str, state: &State, replier: profile::Replier) -> io::Result<PathBuf>;
}

pub struct Control<H> {
    socket: profile::Endpoint,
    path: PathBuf,
    headless: bool,
    test_stall_ns: Option<u64>,
    host: H,
    /// Start (monotonic ns) of the running on-demand capture, which the profile key ends.
    window: Option<u64>,
}

impl<H: Host> Control<H> {
    pub fn new(
        runtime: &Path,
        name: &str,
        state: &State,
        restricted: bool,
        backend: &str,
        loop_tokens: &[(u64, &'static str)],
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

        let poll: &Poll = &state.sync.poll;
        let socket = profile::Endpoint::bind(path.clone())?;
        profile::resources::set_component_socket(path.clone());
        evidence::name_wakeups(
            loop_tokens,
            [
                (TOKEN, "profile control"),
                (BISECT_TIMER, "profile bisect timer"),
                (issue::TOKEN, "issue report"),
            ],
        );
        let control = Self {
            socket,
            path,
            headless: backend == "headless",
            test_stall_ns: None,
            host: H::new(poll)?,
            window: None,
        };

        poll.watch(control.socket.as_fd(), TOKEN)?;
        Ok(Some(control))
    }

    pub fn startup(restricted: bool) {
        // The heap sampler runs only while profiling (or when its own variable asks for it), so
        // ordinary sessions keep no sample tables.
        let session = std::env::var("STILRA_PROFILE").as_deref() == Ok("1");

        if session || std::env::var_os("STILRA_HEAP_SAMPLE_KIB").is_some() {
            stilra_sys_profiling::heap_profile::enable_from_env();
        }

        if restricted {
            return;
        }

        profile::register_control_thread(H::RETENTION);

        if session {
            SESSION.store(true, std::sync::atomic::Ordering::Relaxed);
            wm_gpu::profile_jobs::set_runtime(true);
            H::start_recording();
        }
    }

    pub fn dispatch(&mut self, state: &mut State, config: Option<&Path>) -> io::Result<()> {
        let Self {
            socket,
            path,
            headless,
            test_stall_ns,
            host,
            ..
        } = self;
        socket.dispatch_deferred(|command, replier| {
            if command.starts_with("memory-stats ") {
                H::memory_stats(command, state, replier)?;
                return Ok(None);
            }
            if let Some(case) = command.strip_prefix("bisect ") {
                return host
                    .bisect(case, config, state)
                    .map(|reply| Some(reply.to_owned()));
            }

            if command == "restore" {
                host.restore(state)?;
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

                let directory = H::dump(command, state, replier)?;

                let forwarded = if command == "dump" {
                    format!("dump {}", directory.display())
                } else {
                    command.to_owned()
                };

                forward(path, &forwarded);

                return Ok(None);
            }

            let timed = command.starts_with("timed-");
            let command = if timed {
                let Some(action) =
                    timed_command(command, profile::enabled(), profile::started_ns())?
                else {
                    return Ok(Some("ok active".into()));
                };
                action
            } else {
                command
            };

            let reply = run_command::<H>(command, state, *headless, test_stall_ns)?;
            let reply = if timed && command == "start" {
                format!("ok {}", profile::started_ns())
            } else {
                reply
            };

            if matches!(command, "start" | "stop" | "memory") {
                forward(path, command);
            }

            Ok(Some(reply))
        })
    }

    /// The bisect timer fired: restore the bisected setting.
    pub fn expire_bisect(&mut self, state: &mut State) -> io::Result<()> {
        self.host.expire(state)
    }

    pub fn flush_captures(control: Option<&Self>, state: &mut State) {
        if control.is_some() {
            evidence::publish_clients(state);
            capture::flush(state);
        }
    }

    pub fn apply_toggle(control: Option<&mut Self>, state: &mut State) {
        if state.diagnostics.capture.take_toggle()
            && let Some(control) = control
        {
            control.toggle(state);
        }
    }

    /// The profile key. With `STILRA_PROFILE=1` the session is already recording: save all of
    /// it. Otherwise record until pressed again, which stops and saves.
    fn toggle(&mut self, state: &mut State) {
        state.diagnostics.capture.reset_misses();

        if SESSION.load(std::sync::atomic::Ordering::Relaxed) {
            remember_live_app_ids(state);
            state.diagnostics.capture.request_save(0, false);
            notify(state, &saving_notice("Saving the whole-session profile…"));
        } else if let Some(started) = self.window.take() {
            self.save_window(state, started);
        } else {
            wm_profile_probe::app_ids::clear();
            H::start_recording();
            wm_gpu::profile_jobs::set_runtime(true);
            forward(&self.path, "start");
            // The window starts with the recording, so its dump also carries spilled segments.
            self.window = Some(profile::started_ns());
            let notice = state.seat.keys.profile_notice();
            notify(state, &notice);
        }
    }

    fn save_window(&mut self, state: &mut State, started: u64) {
        remember_live_app_ids(state);
        // `stilra-profile _rolling … stop` stops recording once the files are written.
        state.diagnostics.capture.request_save(started, true);
        notify(state, &saving_notice("Profile captured, saving…"));
    }

    pub fn stall_next_frame(control: Option<&mut Self>, state: &mut State) {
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
            state
                .diagnostics
                .capture
                .frame(now, ns, period, ns > period);
        }
    }

    /// Notify the resource sampler when the compositor event loop enters or
    /// leaves blocking idle so `STILRA_PROFILE=1` incurs 0 wakeups/s at idle.
    pub fn set_idle(idle: bool) {
        // PERF: parks `profile-resources` on idle and wakes it on compositor activity.
        profile::resources::set_idle(idle);
    }
}

/// `message`, plus a clear warning when the recording lost events (a full ring or a slow disk).
fn saving_notice(message: &str) -> String {
    match profile::lost_events() {
        0 => message.to_owned(),
        lost => format!(
            "{message} Warning: {lost} older events were lost (trace buffer full); \
             capture a shorter window or raise STILRA_PROFILE_RING_MIB."
        ),
    }
}

/// The profiler's only user feedback: a desktop notification through the session's notification
/// daemon, and the wm log, which keeps the message when `notify-send` cannot run. Never a banner:
/// a banner makes every frame CPU-composed while it shows.
pub(crate) fn notify(state: &mut State, message: &str) {
    announce(state, "profile", "Profile", message);
}

pub(crate) fn announce(state: &mut State, category: &str, title: &str, message: &str) {
    stilra_log::info!(category, "{message}");
    let command = ["notify-send", "-a", "Stilra", "-t", "5000", title, message];
    if let Err(error) = state.session.programs.run_session(&command) {
        stilra_log::warn!(category, "notify-send unavailable ({error}): {message}");
    }
}

fn run_command<H: Host>(
    command: &str,
    state: &mut State,
    headless: bool,
    test_stall_ns: &mut Option<u64>,
) -> io::Result<String> {
    match command {
        "status" => {}
        "memory" => {
            H::sample_memory(state);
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
            state.diagnostics.capture.reset_misses();
            wm_profile_probe::app_ids::clear();
            H::start_recording();
            wm_gpu::profile_jobs::set_runtime(true);
            *test_stall_ns = headless.then(capture::test_stall).flatten();
        }
        "stop" => {
            remember_live_app_ids(state);
            H::stop_recording();
            wm_gpu::profile_jobs::set_runtime(false);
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

fn forward(path: &Path, command: &str) {
    if let Err(error) = profile::forward_components(path, command) {
        stilra_log::warn!("profile", "component forwarding failed: {error}");
    }
}
