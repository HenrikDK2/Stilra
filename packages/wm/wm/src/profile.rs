mod bisect;
mod capture;
mod dump;
mod evidence;
mod frames;
mod memory;
mod offload;
mod private;
mod retention;
mod session;
pub(crate) mod surfaces;

pub(crate) use capture::Capture;

use crate::State;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs, io,
    os::fd::AsFd,
    path::{Path, PathBuf},
};

use stilra_sys::event::Poll;
use stilra_trace::profile;

pub(crate) const TOKEN: u64 = (1 << 57) + 2;
pub(crate) const BISECT_TIMER: u64 = TOKEN + 1;

thread_local! {
    static APP_IDS: RefCell<BTreeMap<u64, String>> = RefCell::default();
}

pub(crate) fn remember_app_id(id: u32, app_id: Option<&str>) {
    if profile::enabled()
        && let Some(app_id) = app_id
        && app_id.len() <= 1024
    {
        APP_IDS.with_borrow_mut(|ids| {
            let id = u64::from(id);

            if ids.get(&id).is_some_and(|saved| saved == app_id) {
                return;
            }

            ids.insert(id, app_id.to_owned());

            if ids.len() > 4096 {
                ids.pop_first();
            }
        });
    }
}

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
        };

        poll.watch(control.socket.as_fd(), TOKEN)?;
        Ok(Some(control))
    }

    pub(crate) fn startup(restricted: bool) {
        if restricted {
            return;
        }

        profile::register_control_thread(retention::priority);

        if std::env::var("STILRA_PROFILE").as_deref() == Ok("1") {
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
        } = self;
        socket.dispatch_deferred(|command, replier| {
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
                state.show_banner(message);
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

    pub(crate) fn expire_bisect(&mut self, state: &mut State) -> io::Result<()> {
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

    fn toggle(&mut self, state: &mut State) {
        state.profile_capture.reset_misses();

        let command = if profile::enabled() {
            remember_live_app_ids(state);
            stop_recording();
            "stop"
        } else {
            APP_IDS.with_borrow_mut(BTreeMap::clear);
            start_recording();
            "start"
        };
        let _ = profile::forward_components(&self.path, command);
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

fn run_command(
    command: &str,
    state: &mut State,
    headless: bool,
    test_stall_ns: &mut Option<u64>,
) -> io::Result<String> {
    match command {
        "status" => {}
        "memory" => memory::sample(state),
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
            APP_IDS.with_borrow_mut(BTreeMap::clear);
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
        _ => return Err(io::Error::other("expected start, stop or dump [directory]")),
    }

    Ok(String::from("ok"))
}
