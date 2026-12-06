mod frames;
pub(crate) mod surfaces;

use crate::State;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    io::{self, BufWriter, Write},
    os::fd::AsFd,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use stilra_os::AtomicWrite;
use stilra_sys::event::Poll;
use stilra_trace::profile;

pub(crate) const TOKEN: u64 = (1 << 57) + 2;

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
            remember_app_id(surface.id, surface.app_id.as_deref());
        }
    }
}

pub(crate) struct Control {
    socket: profile::Endpoint,
    path: PathBuf,
    headless: bool,
    test_stall_ns: Option<u64>,
}

impl Control {
    pub(crate) fn new(
        runtime: &Path,
        name: &str,
        poll: &Poll,
        restricted: bool,
        headless: bool,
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

        let socket = profile::Endpoint::bind(path.clone())?;
        let control = Self {
            socket,
            path,
            headless,
            test_stall_ns: None,
        };

        poll.watch(control.socket.as_fd(), TOKEN)?;
        Ok(Some(control))
    }

    pub(crate) fn startup(restricted: bool) {
        if restricted {
            return;
        }

        profile::register_control_thread();

        if std::env::var("STILRA_PROFILE").as_deref() == Ok("1") {
            profile::start();
        }
    }

    pub(crate) fn dispatch(&mut self, state: &State) -> io::Result<()> {
        let Self {
            socket,
            path,
            headless,
            test_stall_ns,
        } = self;
        socket.dispatch(|command| {
            let reply = run_command(command, state, *headless, test_stall_ns)?;

            let forwarded = if let Some(directory) = reply.strip_prefix("ok ") {
                format!("dump {directory}")
            } else {
                command.to_owned()
            };
            let _ = profile::forward_components(path, &forwarded);
            Ok(reply)
        })
    }

    pub(crate) fn apply_toggle(control: Option<&mut Self>, state: &mut State) {
        if std::mem::take(&mut state.profile_toggle)
            && let Some(control) = control
        {
            control.toggle(state);
        }
    }

    fn toggle(&mut self, state: &State) {
        let command = if profile::enabled() {
            remember_live_app_ids(state);
            profile::stop();
            "stop"
        } else {
            APP_IDS.with_borrow_mut(BTreeMap::clear);
            profile::start();
            "start"
        };
        let _ = profile::forward_components(&self.path, command);
    }

    pub(crate) fn stall_next_frame(control: Option<&mut Self>, state: &State) {
        if !state.dirty.is_empty()
            && let Some(ns) = control.and_then(|control| control.test_stall_ns.take())
        {
            let _span = profile::span!("compose-test-stall");
            std::thread::sleep(std::time::Duration::from_nanos(ns));
        }
    }
}

fn run_command(
    command: &str,
    state: &State,
    headless: bool,
    test_stall_ns: &mut Option<u64>,
) -> io::Result<String> {
    match command {
        "status" => {}
        "start" => {
            APP_IDS.with_borrow_mut(BTreeMap::clear);
            profile::start();
            *test_stall_ns = headless.then(test_stall).flatten();
        }
        "stop" => {
            remember_live_app_ids(state);
            profile::stop();
            *test_stall_ns = None;
        }
        "dump" => {
            *test_stall_ns = None;
            return dump(None, state);
        }
        command if command.starts_with("dump ") => {
            *test_stall_ns = None;
            return dump(Some(Path::new(&command[5..])), state);
        }
        _ => return Err(io::Error::other("expected start, stop or dump [directory]")),
    }

    Ok(String::from("ok"))
}

fn test_stall() -> Option<u64> {
    let ns = std::env::var("WM_TEST_PROFILE_STALL_NS")
        .ok()?
        .parse::<u64>()
        .ok()?;
    (ns > 0 && ns <= 250_000_000).then_some(ns)
}

fn dump(directory: Option<&Path>, state: &State) -> io::Result<String> {
    let directory = match directory {
        Some(path) if path.is_absolute() => path.to_owned(),
        Some(_) => return Err(io::Error::other("profile directory must be absolute")),
        None => {
            let root =
                stilra_os::xdg::state_home().ok_or_else(|| io::Error::other("no state home"))?;
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?;
            root.join("stilra/profiles")
                .join(timestamp.as_nanos().to_string())
        }
    };

    remember_live_app_ids(state);
    let snapshot = profile::snapshot();
    fs::create_dir_all(&directory)?;
    write_file(directory.join("wm.trace.json"), |out| {
        snapshot.write_chrome(out)
    })?;
    write_file(directory.join("frames.jsonl"), |out| {
        frames::write(out, &snapshot, state)
    })?;
    write_file(directory.join("session.json"), |out| {
        metadata(out, state, &snapshot)
    })?;

    Ok(format!("ok {}", directory.display()))
}

fn metadata(out: &mut impl Write, state: &State, recording: &profile::Snapshot) -> io::Result<()> {
    let renderer = if state.gpu.is_some() {
        "vulkan"
    } else {
        "software"
    };
    write!(
        out,
        r#"{{"version":1,"renderer":"{renderer}","dropped_events":{},"overwritten_events":{},"#,
        recording.dropped(),
        recording.overwritten()
    )?;
    out.write_all(br#""outputs":["#)?;

    for (index, output) in state.outputs.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        write!(out, r#"{{"id":{},"name":"#, output.id)?;
        profile::json_string(out, &output.name)?;
        let (width, height) = output.native_size();
        write!(
            out,
            r#","width":{width},"height":{height},"refresh_mhz":{},"scale":{}}}"#,
            output.refresh_mhz,
            output.scale.factor()
        )?;
    }

    writeln!(out, "]}}")
}

fn write_file(
    path: PathBuf,
    write: impl FnOnce(&mut BufWriter<&mut fs::File>) -> io::Result<()>,
) -> io::Result<()> {
    AtomicWrite::private(path).write_with(|file| {
        let mut out = BufWriter::new(file);
        write(&mut out)?;
        out.flush()
    })
}
