use super::{BUDGET, File, MAX_GROUP_ENTRIES, RT_GROUP_ICON, RT_ICON, Reader, Resources, u16_at};
use crate::program_artwork::{Limits, Tile};

// Bound both the number of decode attempts and directory walks independently
// of the reader's byte budget, even with repeated references to tiny images.
const MAX_GROUPS: usize = 8;
const MAX_LANGUAGES: usize = 8;
const MAX_ATTEMPTS: usize = 32;

struct Candidate {
    id: u16,
    side: usize,
    depth: u16,
}

/// Prefers the smallest side that is at least `wanted`, else the largest, then
/// the deepest colour.
fn candidates(group: &[u8], wanted: usize) -> Option<Vec<Candidate>> {
    if u16_at(group, 0)? != 0 || u16_at(group, 2)? != 1 {
        return None;
    }

    let count = usize::from(u16_at(group, 4)?).min(MAX_GROUP_ENTRIES);

    let mut ranked: Vec<_> = group
        .get(6..)?
        .as_chunks::<14>()
        .0
        .iter()
        .take(count)
        .filter_map(|row| {
            let side = |byte: u8| if byte == 0 { 256 } else { usize::from(byte) };
            Some(Candidate {
                id: u16_at(row, 12)?,
                side: side(row[0]).max(side(row[1])),
                depth: u16_at(row, 6)?,
            })
        })
        .collect();
    ranked.sort_by_key(|candidate| {
        (
            candidate.side < wanted,
            if candidate.side >= wanted {
                candidate.side
            } else {
                usize::MAX - candidate.side
            },
            std::cmp::Reverse(candidate.depth),
        )
    });
    Some(ranked)
}

struct Frames {
    size: (usize, usize),
    limits: Limits,
    tried: std::collections::BTreeSet<u32>,
}

impl Frames {
    fn decode(
        &mut self,
        resources: &Resources,
        reader: &mut Reader<'_>,
        directory: u32,
        language: u32,
    ) -> Option<Tile> {
        let mut images = resources.children(reader, directory)?;
        images.sort_by_key(|(id, _)| (*id != language, *id != 0));
        for (_, offset) in images.into_iter().take(MAX_LANGUAGES) {
            if self.tried.len() == MAX_ATTEMPTS {
                return None;
            }
            if !self.tried.insert(offset) {
                continue;
            }
            if let Some(bytes) = resources.leaf(reader, offset, RT_ICON, self.limits.bytes)
                && let Ok(tile) = Tile::decode_icon_resource(&bytes, self.size, self.limits.pixels)
                && tile.pixels.iter().any(|pixel| pixel >> 24 != 0)
            {
                return Some(tile);
            }
        }
        None
    }
}

pub(in crate::program_artwork) fn read_icon(
    file: &File,
    length: u64,
    size: (usize, usize),
    limits: Limits,
    cancelled: &dyn Fn() -> bool,
) -> Option<Tile> {
    let mut reader = Reader {
        file,
        length,
        budget: BUDGET,
        cancelled,
    };
    let resources = Resources::locate(&mut reader)?;
    let types = resources.directory(&mut reader, 0)?;
    let names = |kind| types.iter().find(|(id, _)| *id == kind).map(|row| row.1);
    let groups = names(RT_GROUP_ICON)
        .and_then(|offset| resources.children(&mut reader, offset))
        .unwrap_or_default();
    let icons = resources.children(&mut reader, names(RT_ICON)?)?;
    let mut frames = Frames {
        size,
        limits,
        tried: Default::default(),
    };
    // Numeric PE IDs normally arrive sorted. Preserve the file's order for
    // orphan recovery, even when a nonstandard tool emits an unsorted index.
    let sorted = icons.is_sorted_by_key(|row| row.0);
    let lookup = |id: u32| {
        if sorted {
            icons
                .binary_search_by_key(&id, |row| row.0)
                .ok()
                .map(|i| icons[i].1)
        } else {
            icons.iter().find(|row| row.0 == id).map(|row| row.1)
        }
    };
    // Windows enumerates named groups before numeric ones. The group's
    // individual icon references are always numeric, even for MAINICON.
    for (_, group) in groups.into_iter().take(MAX_GROUPS) {
        let Some(languages) = resources.children(&mut reader, group) else {
            continue;
        };
        for (language, data) in languages.into_iter().take(MAX_LANGUAGES) {
            let Some(ranked) = resources
                .leaf(&mut reader, data, RT_GROUP_ICON, limits.bytes)
                .and_then(|bytes| candidates(&bytes, size.0.max(size.1)))
            else {
                continue;
            };
            for candidate in ranked {
                if frames.tried.len() == MAX_ATTEMPTS || cancelled() {
                    return None;
                }
                if let Some(name) = lookup(u32::from(candidate.id))
                    && let Some(tile) = frames.decode(&resources, &mut reader, name, language)
                {
                    return Some(tile);
                }
            }
        }
    }

    // Some programs have raw icon resources without a usable group.
    // Keep the same read and decode budgets and prefer neutral language.
    for (_, directory) in icons.into_iter().take(MAX_ATTEMPTS) {
        if frames.tried.len() == MAX_ATTEMPTS || cancelled() {
            break;
        }
        if let Some(tile) = frames.decode(&resources, &mut reader, directory, 0) {
            return Some(tile);
        }
    }
    None
}
