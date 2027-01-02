//! `wl_shm`: pools and their buffers. The pixels are read in `wm_buffer::shm`.

mod pool;

use crate::user_data::Data;
use wayland_server::DisplayHandle;
use wayland_server::protocol::wl_shm;
use wm_state::State;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, wl_shm::WlShm, _>(1, Data(()));
}
