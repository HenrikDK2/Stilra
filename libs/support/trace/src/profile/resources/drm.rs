//! Per-process DRM client usage from `fdinfo`.
use super::{
    Row,
    procfs::{self, Tag},
};

fn add(slots: &mut [(Tag, u64); 2], key: &[u8], value: u64) {
    let tag = Tag::new(key);

    if let Some(slot) = slots.iter_mut().find(|slot| slot.0.as_bytes() == key) {
        slot.1 += value;
    } else if let Some(slot) = slots.iter_mut().find(|slot| slot.0.as_bytes().is_empty()) {
        *slot = (tag, value);
    }
}

pub(super) fn read(pid: u32, drm_fds: &[u32], row: &mut Row) {
    row.engines = [(Tag::default(), 0); 2];
    row.memory = [(Tag::default(), 0); 2];
    let mut clients = [0u64; 8];
    let mut seen = 0;
    let mut buffer = [0; 4096];
    let mut storage = [0; 96];

    for fd in drm_fds {
        let path = procfs::path(&mut storage, format_args!("/proc/{pid}/fdinfo/{fd}"));
        let bytes = procfs::read(path, &mut buffer);
        let client = bytes
            .split(|byte| *byte == b'\n')
            .filter_map(procfs::drm_line)
            .find(|line| line.0 == b"drm-client-id")
            .map(|line| line.1);

        // A duplicated descriptor reports the same client counters.
        let Some(client) = client.filter(|client| !clients[..seen].contains(client)) else {
            continue;
        };

        if seen < clients.len() {
            clients[seen] = client;
            seen += 1;
        }

        for (key, value, unit) in bytes
            .split(|byte| *byte == b'\n')
            .filter_map(procfs::drm_line)
        {
            if key.starts_with(b"drm-engine-") && unit == b"ns" {
                add(&mut row.engines, key, value);
            } else if key.starts_with(b"drm-memory-") || key.starts_with(b"drm-resident-") {
                add(&mut row.memory, key, procfs::drm_bytes(value, unit));
            }
        }
    }
}
