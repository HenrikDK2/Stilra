//! Cases driving the in-process client (`wm-testkit`) against a `PassHarness`.

use wayland_client::protocol::wl_shm;
use wm_testkit::client::{Client, WindowId, solid_buffer};

mod cleanup;
mod density;
mod icon;
mod panel;
mod seat;
mod viewport;
