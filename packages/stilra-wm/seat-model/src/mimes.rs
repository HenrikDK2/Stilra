//! Bounds on the MIME types a client source announces. Every offer sends one event per type
//! to the focused client, so an unbounded list floods whichever client is focused next.

/// Most types one source keeps; later ones are ignored.
pub const MAX_MIMES: usize = 128;

/// Longest type kept, so one source's list stays below 32 KiB.
pub const MAX_MIME_BYTES: usize = 255;

/// Adds `mime` to `list` unless it is a duplicate, too long or the list is full.
pub fn add(list: &mut Vec<String>, mime: String) {
    if list.len() < MAX_MIMES && mime.len() <= MAX_MIME_BYTES && !list.contains(&mime) {
        list.push(mime);
    }
}

/// Most data devices (or primary-selection devices) one client may hold; toolkits make one
/// per seat.
const MAX_DEVICES: usize = 16;

/// Whether `devices` already holds the limit for the client of `new`, not counting `new`.
#[inline]
pub fn too_many_devices<R: wayland_server::Resource>(devices: &[R], new: &R) -> bool {
    devices
        .iter()
        .filter(|device| device.is_alive() && device.id().same_client_as(&new.id()))
        .count()
        >= MAX_DEVICES
}
