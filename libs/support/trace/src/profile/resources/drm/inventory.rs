//! Bounded descriptor discovery and reads that distinguish truncation from end of file.
use super::{FD_LIMIT, FDINFO_BYTES, FDS, INVENTORY_ERROR, Inventory, SCAN_LIMIT, SCANNED_FDS};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

pub(super) fn refresh(inventory: &mut Inventory, pid: u32, now: u64) {
    *inventory = Inventory {
        observed_ns: now,
        ..Inventory::default()
    };
    let entries = match fs::read_dir(format!("/proc/{pid}/fd")) {
        Ok(entries) => entries,
        Err(_) => {
            inventory.flags |= INVENTORY_ERROR;
            return;
        }
    };

    for (index, entry) in entries.enumerate() {
        if index == SCANNED_FDS {
            inventory.flags |= SCAN_LIMIT;
            break;
        }

        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                inventory.flags |= INVENTORY_ERROR;
                continue;
            }
        };
        let target = match fs::read_link(entry.path()) {
            Ok(target) => target,
            Err(_) => {
                inventory.flags |= INVENTORY_ERROR;
                continue;
            }
        };

        if !target.starts_with("/dev/dri/") {
            continue;
        }

        let Some(fd) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
        else {
            inventory.flags |= INVENTORY_ERROR;
            continue;
        };

        if !insert(inventory, fd) {
            break;
        }
    }
}

pub(super) fn insert(inventory: &mut Inventory, fd: u32) -> bool {
    if inventory.len == FDS {
        inventory.flags |= FD_LIMIT;
        return false;
    }

    inventory.fds[inventory.len] = fd;
    inventory.len += 1;
    true
}

pub(super) fn read<'a>(
    path: &Path,
    buffer: &'a mut [u8; FDINFO_BYTES + 1],
) -> io::Result<(&'a [u8], bool)> {
    bounded(&mut File::open(path)?, buffer)
}

pub(super) fn bounded<'a>(
    reader: &mut impl Read,
    buffer: &'a mut [u8; FDINFO_BYTES + 1],
) -> io::Result<(&'a [u8], bool)> {
    let mut used = 0;

    while used < buffer.len() {
        match reader.read(&mut buffer[used..]) {
            Ok(0) => break,
            Ok(count) => used += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }

    let truncated = used > FDINFO_BYTES;

    if truncated {
        // A numeric suffix cut by the byte limit must never become a smaller valid value.
        used = buffer[..FDINFO_BYTES]
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |index| index + 1);
    }

    Ok((&buffer[..used], truncated))
}
