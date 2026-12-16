//! Bounded DRM observations; region summaries deliberately aggregate device/client identity.
mod export;
mod inventory;
mod parse;
#[cfg(test)]
mod tests;

use super::procfs::{self, Tag};
use std::io::{self, Write};

const FDS: usize = 32;
const CLIENTS: usize = 16;
const REGIONS: usize = 4;
const ENGINES: usize = 2;
const FDINFO_BYTES: usize = 4096;
const SCANNED_FDS: usize = 512;
const CATEGORIES: [&str; 5] = ["total", "shared", "resident", "active", "purgeable"];
const ALL_CATEGORIES: u8 = (1 << CATEGORIES.len()) - 1;

const INVENTORY_ERROR: u16 = 1 << 0;
const FD_LIMIT: u16 = 1 << 1;
const CLIENT_LIMIT: u16 = 1 << 2;
const REGION_LIMIT: u16 = 1 << 3;
const ENGINE_LIMIT: u16 = 1 << 4;
const NAME_LIMIT: u16 = 1 << 5;
const FDINFO_LIMIT: u16 = 1 << 6;
const IDENTITY_ERROR: u16 = 1 << 7;
const INVALID_VALUE: u16 = 1 << 8;
const OVERFLOW: u16 = 1 << 9;
const CONFLICT: u16 = 1 << 10;
const STALE_INVENTORY: u16 = 1 << 11;
const SCAN_LIMIT: u16 = 1 << 12;
const FDINFO_ERROR: u16 = 1 << 13;
const INVALID_NAME: u16 = 1 << 14;
const TRUNCATED: u16 =
    FD_LIMIT | CLIENT_LIMIT | REGION_LIMIT | ENGINE_LIMIT | NAME_LIMIT | FDINFO_LIMIT | SCAN_LIMIT;
const REASONS: &[(&str, u16)] = &[
    ("fd_inventory_unavailable", INVENTORY_ERROR),
    ("descriptor_limit", FD_LIMIT),
    ("client_limit", CLIENT_LIMIT),
    ("memory_region_limit", REGION_LIMIT),
    ("engine_limit", ENGINE_LIMIT),
    ("name_limit", NAME_LIMIT),
    ("fdinfo_byte_limit", FDINFO_LIMIT),
    ("client_identity_unavailable", IDENTITY_ERROR),
    ("invalid_counter", INVALID_VALUE),
    ("arithmetic_overflow", OVERFLOW),
    ("conflicting_counter_values", CONFLICT),
    ("cached_descriptor_inventory", STALE_INVENTORY),
    ("descriptor_scan_limit", SCAN_LIMIT),
    ("fdinfo_unavailable", FDINFO_ERROR),
    ("invalid_counter_name", INVALID_NAME),
];

#[derive(Clone, Copy, Default)]
struct Engine {
    name: Tag,
    value: u64,
    invalid: bool,
}

#[derive(Clone, Copy, Default)]
struct Region {
    name: Tag,
    values: [u64; 5],
    present: u8,
    invalid: u8,
    partial: u8,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Sample {
    engines: [Engine; ENGINES],
    regions: [Region; REGIONS],
    observed_ns: u64,
    inventory_ns: u64,
    flags: u16,
    clients: u8,
    fds: u8,
}

#[derive(Default)]
pub(super) struct Inventory {
    fds: [u32; FDS],
    len: usize,
    flags: u16,
    observed_ns: u64,
}

impl Inventory {
    pub(super) fn refresh_if_due(&mut self, pid: u32, now: u64, heavy_n: u64) {
        if self.observed_ns == 0 || heavy_n % 30 == 1 || self.len == 0 && heavy_n < 3 {
            inventory::refresh(self, pid, now);
        }
    }
}

struct Collector {
    sample: Sample,
    identities: [parse::Identity; CLIENTS],
}

impl Collector {
    fn new(observed_ns: u64, inventory: &Inventory) -> Self {
        let stale = u16::from(inventory.observed_ns != observed_ns) * STALE_INVENTORY;
        Self {
            sample: Sample {
                observed_ns,
                inventory_ns: inventory.observed_ns,
                flags: inventory.flags | stale,
                fds: inventory.len as u8,
                ..Sample::default()
            },
            identities: [parse::Identity::default(); CLIENTS],
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        let identity = match parse::identity(bytes) {
            Ok(identity) => identity,
            Err(flag) => {
                self.sample.flags |= flag;
                return;
            }
        };
        let count = usize::from(self.sample.clients);

        if self.identities[..count].contains(&identity) {
            return;
        }

        if count == CLIENTS {
            self.sample.flags |= CLIENT_LIMIT;
            return;
        }

        self.identities[count] = identity;
        let parsed = parse::counters(bytes);
        self.sample.flags |= parsed.flags;
        self.merge_regions(&parsed, count);
        self.merge_engines(&parsed);
        self.sample.clients += 1;
    }

    fn merge_regions(&mut self, other: &Sample, previous: usize) {
        for region in &mut self.sample.regions {
            if !other.regions.iter().any(|other| other.name == region.name) {
                region.partial |= ALL_CATEGORIES;
            }
        }

        for region in other
            .regions
            .iter()
            .filter(|region| !region.name.as_bytes().is_empty())
        {
            let slot = self
                .sample
                .regions
                .iter()
                .position(|known| known.name == region.name)
                .or_else(|| {
                    self.sample
                        .regions
                        .iter()
                        .position(|known| known.name.as_bytes().is_empty())
                });
            let Some(slot) = slot else {
                self.sample.flags |= REGION_LIMIT;
                continue;
            };
            let target = &mut self.sample.regions[slot];

            if target.name.as_bytes().is_empty() {
                target.name = region.name;
                target.partial = if previous == 0 { 0 } else { ALL_CATEGORIES };
            }

            target.partial |= region.partial | (!region.present & ALL_CATEGORIES);
            target.present |= region.present;
            target.invalid |= region.invalid;

            for index in 0..CATEGORIES.len() {
                if region.present & !region.invalid & (1 << index) != 0 {
                    if let Some(sum) = target.values[index].checked_add(region.values[index]) {
                        target.values[index] = sum;
                    } else {
                        target.invalid |= 1 << index;
                        self.sample.flags |= OVERFLOW;
                    }
                }
            }
        }
    }

    fn merge_engines(&mut self, other: &Sample) {
        for engine in other
            .engines
            .iter()
            .filter(|engine| !engine.name.as_bytes().is_empty())
        {
            let slot = self
                .sample
                .engines
                .iter()
                .position(|known| known.name == engine.name)
                .or_else(|| {
                    self.sample
                        .engines
                        .iter()
                        .position(|known| known.name.as_bytes().is_empty())
                });
            let Some(slot) = slot else {
                self.sample.flags |= ENGINE_LIMIT;
                continue;
            };
            let target = &mut self.sample.engines[slot];
            target.name = engine.name;
            target.invalid |= engine.invalid;

            if let Some(sum) = target.value.checked_add(engine.value) {
                target.value = sum;
            } else {
                target.invalid = true;
                self.sample.flags |= OVERFLOW;
            }
        }
    }
}

pub(super) fn read(pid: u32, inventory: &Inventory, observed_ns: u64) -> Sample {
    let mut collector = Collector::new(observed_ns, inventory);
    let mut buffer = [0; FDINFO_BYTES + 1];
    let mut storage = [0; 96];

    for fd in &inventory.fds[..inventory.len] {
        let path = procfs::path(&mut storage, format_args!("/proc/{pid}/fdinfo/{fd}"));

        match inventory::read(path, &mut buffer) {
            Ok((bytes, truncated)) => {
                collector.sample.flags |= u16::from(truncated) * FDINFO_LIMIT;
                collector.push(bytes);
            }
            Err(_) => collector.sample.flags |= FDINFO_ERROR,
        }
    }

    collector.sample
}

pub(super) fn write(out: &mut impl Write, sample: &Sample) -> io::Result<()> {
    export::write(out, sample)
}
