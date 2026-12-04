//! Test stand-in for wm-portal over the private `wm_share_v1` protocol.
//!
//! `share-portal CMD OUT DIR` runs as the command in `WM_PORTAL`: it reads one
//! command per line from the `CMD` FIFO and writes exactly one reply line per
//! command to the `OUT` FIFO. Frames read with `wait` are written as raw RGB to
//! `DIR/<session>.rgb`. The command set is documented in `scripts/share_flow.py`.
//!
//! `share-globals` connects like a normal client and prints on stderr whether
//! the share globals are visible: `globals share=<0|1> launcher=<0|1>`.
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    error::Error,
    fmt,
    fs::File,
    io::{BufRead, BufReader, Write},
    os::fd::OwnedFd,
    path::PathBuf,
};

use wayland_client::{Connection, globals::registry_queue_init};
use wm_sys::shared_mapping::SharedMapping;

mod commands;
mod events;
mod picker;

use picker::PickerView;

use protocol::{
    wm_share_consent_v1::WmShareConsentV1, wm_share_pool_v1::WmSharePoolV1,
    wm_share_session_v1::WmShareSessionV1, wm_share_v1::WmShareV1,
};

/// Client bindings generated from the private share protocol.
pub mod protocol {
    use ::wayland_client;

    mod __interfaces {
        wayland_scanner::generate_interfaces!("protocols/wm-share-v1.xml");
    }

    use __interfaces::*;
    wayland_scanner::generate_client_code!("protocols/wm-share-v1.xml");
}

type Outcome<T> = Result<T, Box<dyn Error>>;

/// Variables the session environment spec requires wm to set for the portal.
const ENVIRONMENT: [&str; 5] = [
    "XDG_SESSION_TYPE",
    "XDG_CURRENT_DESKTOP",
    "NIXOS_OZONE_WL",
    "ELECTRON_OZONE_PLATFORM_HINT",
    "WAYLAND_DISPLAY",
];

/// Width and height in pixels.
#[derive(Clone, Copy, Default)]
struct Size {
    width: u32,
    height: u32,
}

impl fmt::Display for Size {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}x{}", self.width, self.height)
    }
}

/// A rectangle in buffer pixels, printed as `x,y,w,h`.
#[derive(Clone, Copy)]
struct Rect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl fmt::Display for Rect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{},{},{},{}",
            self.x, self.y, self.width, self.height
        )
    }
}

/// Everything one negotiation sequence (constraints .. done) announced.
#[derive(Default)]
struct Offer {
    stream: Size,
    max: Size,
    formats: Vec<u32>,
    share_dmabuf: u32,
    keepalive_ms: u32,
}

/// Whether wm answered a `buffer_pool` request yet.
enum Allocation {
    Pending,
    Ready(Size),
    Failed,
}

/// One memfd-backed pool slot; mapped on the first pixel read.
struct Slot {
    fd: OwnedFd,
    offset: u32,
    stride: u32,
    size: u32,
    mapping: Option<SharedMapping>,
}

/// User data of a pool object: owning session name and which pool of it.
struct PoolTag {
    session: String,
    generation: u32,
}

/// The latest pool of a session; older pools are destroyed on replacement.
struct Pool {
    object: WmSharePoolV1,
    generation: u32,
    slots: BTreeMap<u32, Slot>,
    allocation: Allocation,
}

/// Client-side view of one share session, keyed by its flow name.
struct Stream {
    session: WmShareSessionV1,
    /// Sequence being received; moved to `agreed` on the first `done`.
    offer: Offer,
    agreed: Offer,
    /// Latest `done` serial; the default for `pool`.
    serial: u32,
    /// True until the first `done` or `stopped` answers `create_session`.
    negotiating: bool,
    stopped: Option<u32>,
    pool: Option<Pool>,
    pools_made: u32,
    /// Damage events received since the last `ready` or `capture_failed`.
    damage: Vec<Rect>,
}

/// A filled frame as reported by `ready`.
struct Frame {
    crop: Rect,
    seq: u32,
    rects: Vec<Rect>,
}

/// A `ready` or `capture_failed` (with its reason) waiting for `wait`.
struct Delivery {
    session: String,
    slot: u32,
    frame: Result<Frame, u32>,
}

/// Dispatch state: everything wm sent, stored until a command reads it.
#[derive(Default)]
struct Portal {
    /// Set after the bind roundtrip; later config and private become events.
    bound: bool,
    cursor_modes: u32,
    memory: u32,
    config: Vec<u32>,
    private: u32,
    /// Async event tokens for `poll`, oldest first.
    events: Vec<String>,
    deliveries: VecDeque<Delivery>,
    streams: HashMap<String, Stream>,
    picker: Option<PickerView>,
    /// Unanswered consent dialogs, oldest first.
    consents: VecDeque<WmShareConsentV1>,
}

pub fn run(mode: &str) -> Outcome<()> {
    if mode == "share-globals" {
        return globals();
    }

    let arguments: Vec<String> = std::env::args().skip(2).collect();

    let [commands, replies, directory] = arguments.as_slice() else {
        return Err("usage: share-portal CMD OUT DIR".into());
    };

    // Same open order as the flow: commands first, then replies.
    let commands = BufReader::new(File::open(commands)?);
    let mut replies = File::options().write(true).open(replies)?;
    reply(&mut replies, &environment())?;

    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Portal>(&connection)?;
    let mut state = Portal::default();
    let handle = queue.handle();

    let Ok(share) = globals.bind::<WmShareV1, _, _>(&handle, 1..=1, ()) else {
        reply(&mut replies, "portal unbound")?;

        return serve_exit_only(commands, &mut replies);
    };

    queue.roundtrip(&mut state)?;
    reply(&mut replies, &state.bound_line())?;
    state.bound = true;

    let mut driver = commands::Driver::new(queue, state, share, PathBuf::from(directory));

    for command in commands.lines() {
        let command = command?;

        if command == "exit" {
            reply(&mut replies, "bye")?;

            return Ok(());
        }

        let answer = driver.execute(&command)?;
        reply(&mut replies, &answer)?;
    }

    Ok(())
}

impl Portal {
    fn bound_line(&self) -> String {
        let config: Vec<String> = self.config.iter().map(u32::to_string).collect();

        format!(
            "portal bound cursor={} memory={} private={} config={}",
            self.cursor_modes,
            self.memory,
            self.private,
            config.join(",")
        )
    }
}

/// `portal env NAME=value ...`; unset variables print an empty value.
fn environment() -> String {
    let fields: Vec<String> = ENVIRONMENT
        .iter()
        .map(|name| format!("{name}={}", std::env::var(name).unwrap_or_default()))
        .collect();

    format!("portal env {}", fields.join(" "))
}

/// Without the share global only `exit` does anything.
fn serve_exit_only(commands: BufReader<File>, replies: &mut File) -> Outcome<()> {
    for command in commands.lines() {
        let command = command?;

        if command == "exit" {
            reply(replies, "bye")?;

            return Ok(());
        }

        reply(replies, &format!("error {command}"))?;
    }

    Ok(())
}

fn reply(replies: &mut File, text: &str) -> Outcome<()> {
    writeln!(replies, "{text}")?;
    replies.flush()?;

    Ok(())
}

fn globals() -> Outcome<()> {
    let connection = Connection::connect_to_env()?;
    let (globals, _queue) = registry_queue_init::<Portal>(&connection)?;
    let listed = globals.contents().clone_list();
    let visible =
        |interface: &str| u8::from(listed.iter().any(|global| global.interface == interface));

    eprintln!(
        "globals share={} launcher={}",
        visible("wm_share_v1"),
        visible("wm_share_launcher_v1")
    );

    Ok(())
}
