//! `wm-bench`: input injection and the clients of the desktop stress run.
mod buffers;
mod content;
mod damage;
mod dmabuf;
mod keyboard;
mod pointer;
mod portal;
mod portal_cli;
#[cfg(test)]
mod portal_tests;
mod share_session;
mod slot_buffers;
mod surface;
mod surface_mode;
use std::{
    env,
    io::{self, BufRead, Write},
    os::fd::AsFd,
};
use stilra_wlclient::{ignore_registry, noop_core};

use wayland_client::{Connection, globals::registry_queue_init, protocol::wl_seat};

use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};

use stilra_sys::time::monotonic_ns;
use stilra_wlclient::connect_private_display as private_connection;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Surface and wallpaper size used when `WM_BENCH_SIZE` is unset.
const DEFAULT_SIZE: &str = "320x240";

/// Largest accepted surface or wallpaper width and height.
const MAX_DIMENSION: i32 = 8192;

const USAGE: &str = "usage: wm-bench COMMAND\n\
    \n\
    commands:\n\
    \x20 key [tap:|down:|up:]COMBO...\n\
    \x20 stream\n\x20 share-session\n\
    \x20 pointer [move X Y | button left|right down|up | scroll DY | drag left|right X Y]\n\
    \x20 surface [still|animate|echo] [stress]\n\
    \x20 dmabuf hdr|late\n\
    \x20 portal wait-owner ADDRESS NAME... | cast ADDRESS -- PROGRAM ARGS...\n\
    ";

/// Wayland dispatch state for clients that only bind globals and send requests.
struct State;

ignore_registry!(State);

noop_core!(State: wl_seat::WlSeat, ZwpVirtualKeyboardManagerV1, ZwpVirtualKeyboardV1);

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let command_args = args.get(1..).unwrap_or_default();

    match args.first().map(String::as_str) {
        Some("pointer") => pointer::run(command_args),
        Some("key") => keyboard::run(command_args, false),
        Some("surface") => surface::run(command_args),
        Some("dmabuf") => dmabuf::run(command_args),
        Some("stream") => keyboard::run(&[], true),
        Some("share-session") => share_session::run(),
        Some("portal") => std::process::exit(portal_cli::main(command_args)?),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
}
