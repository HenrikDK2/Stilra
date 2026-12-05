//! Direct-capture clients for the policy flows.
//!
//! All modes print one line per observation on stderr and read commands on stdin; `x` exits.
//! - `policy-ext`: ext-image-copy-capture on one connection. `s` opens a session and prints
//!   `session N ready` or `session N stopped`; `f N` captures a frame of session N, prints
//!   `frame N requested`, then `frame N ready|failed`; `c` opens a pointer cursor session
//!   that prints `cursor enter|leave`; `p` roundtrips so late events print, then `synced`.
//! - `policy-wlr`: wlr-screencopy. `c` copies the output: `wlr failed` when refused at once,
//!   else `wlr requested`, then `wlr ready|failed`.
//! - `policy-list`: ext-foreign-toplevel-list. Prints `list absent` and exits when the global
//!   is not advertised, else `list bound N`; `r` roundtrips (`list N`), `w` waits for a
//!   toplevel (`list listed N`).
use super::*;
use wayland_client::globals::GlobalList;

mod ext;
mod list;
mod wlr;

pub fn run(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    match mode {
        "policy-ext" => ext::run(),
        "policy-wlr" => wlr::run(),
        "policy-list" => list::run(),
        other => Err(format!("unknown policy mode {other}").into()),
    }
}

/// A shm buffer of `width` x `height` XRGB8888 pixels; its content is never read.
fn shm_buffer<D>(
    globals: &GlobalList,
    handle: &QueueHandle<D>,
    width: u32,
    height: u32,
) -> Result<wl_buffer::WlBuffer, Box<dyn std::error::Error>>
where
    D: Dispatch<wl_shm::WlShm, ()>
        + Dispatch<wl_shm_pool::WlShmPool, ()>
        + Dispatch<wl_buffer::WlBuffer, ()>
        + 'static,
{
    let stride = width * 4;
    let len = stride as usize * height as usize;
    let file = stilra_sys::memory::anonymous_file()?;
    file.set_len(len as u64)?;

    let shm: wl_shm::WlShm = globals.bind(handle, 1..=1, ())?;
    let pool = shm.create_pool(std::os::fd::AsFd::as_fd(&file), len as i32, handle, ());

    let buffer = pool.create_buffer(
        0,
        width as i32,
        height as i32,
        stride as i32,
        wl_shm::Format::Xrgb8888,
        handle,
        (),
    );

    pool.destroy();

    Ok(buffer)
}
