//! On-disk snapshot of a derived ctx index, `.target/ctx/view.bin`, answered without loading it.
//!
//! A warm call checks the stamps of every indexed file and directory (a new or removed file moves
//! its directory's stamp), reads the small file table and then looks terms up with positioned
//! reads in open-addressing tables, so the cost is the stat sweep and the few lists a query
//! touches. Any mismatch returns `None` and the caller rebuilds the index and rewrites this file.
//! Keyed on `MAGIC` (bump it with any change to parsing, terms or this layout), not on the build.

use super::ctx_cache::{Stamp, decode_items, encode_items, stamp_of};
use super::ctx_disk::{DiskMap, append, put_word, real, take, word, write_map};
use super::ctx_index::{Crate, View};
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::Arc;

const MAGIC: &[u8; 16] = b"ctx-snap 4\n\0\0\0\0\0";
const HEADER: usize = 16 + 8 * 16;

pub fn write(root: &Path, view: &View, stamps: &[Stamp], dirs: &[(String, Stamp)]) -> Option<()> {
    let mut out = vec![0_u8; HEADER];
    let mut meta = Vec::new();
    let text = |out: &mut Vec<u8>, value: &str| {
        put_word(out, value.len());
        out.extend(value.as_bytes());
    };

    put_word(&mut meta, view.paths.len());

    for (index, path) in view.paths.iter().enumerate() {
        text(&mut meta, path);
        meta.extend(stamps[index].0.to_le_bytes());
        meta.extend(stamps[index].1.to_le_bytes());
        meta.extend(view.lens[index].to_bits().to_le_bytes());
        put_word(&mut meta, view.lines(index));
    }

    meta.extend(view.avg.to_le_bytes());
    meta.extend(view.slen.to_le_bytes());
    put_word(&mut meta, view.crates.len());

    for krate in &view.crates {
        text(&mut meta, &krate.name);
        text(&mut meta, &krate.dir);
        put_word(&mut meta, krate.deps.len());
        krate.deps.iter().for_each(|dep| text(&mut meta, dep));
    }

    put_word(&mut meta, dirs.len());

    for (dir, stamp) in dirs {
        text(&mut meta, dir);
        meta.extend(stamp.0.to_le_bytes());
        meta.extend(stamp.1.to_le_bytes());
    }

    let meta_at = append(&mut out, &meta);
    let (mut table, mut blob) = (Vec::new(), Vec::new());

    for fid in 0..view.paths.len() {
        table.extend((blob.len() as u64).to_le_bytes());
        encode_items(&mut blob, view.items(fid));
    }

    table.extend((blob.len() as u64).to_le_bytes());
    let table_at = append(&mut out, &table);
    let blob_at = append(&mut out, &blob);
    let maps = [
        write_map(&mut out, view.post.iter()),
        write_map(&mut out, view.spost.iter()),
        write_map(&mut out, view.ids.iter()),
    ];
    let mut header = MAGIC.to_vec();
    let mut fields = vec![meta_at, meta.len() as u64, table_at, blob_at];
    fields.extend(maps.iter().flatten());
    fields
        .iter()
        .for_each(|value| header.extend(value.to_le_bytes()));
    out[..HEADER].copy_from_slice(&header);

    let dir = root.join(".target/ctx");
    let temp = dir.join(format!("view.bin.{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&temp, out).ok()?;

    std::fs::rename(&temp, dir.join("view.bin"))
        .ok()
        .or_else(|| {
            let _ = std::fs::remove_file(&temp);
            None
        })
}

fn same_stamps(root: &Path, items: &[(String, Stamp)]) -> bool {
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    let size = items.len().div_ceil(workers).max(1);

    std::thread::scope(|scope| {
        // Spawn every worker before joining the first.
        let mut handles = Vec::new();
        for chunk in items.chunks(size) {
            handles.push(scope.spawn(move || {
                chunk
                    .iter()
                    .all(|(path, stamp)| stamp_of(&root.join(path)) == Some(*stamp))
            }));
        }

        handles.into_iter().all(|h| h.join().unwrap_or(false))
    })
}

fn long(bytes: &mut &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(take(bytes, 8)?.try_into().ok()?))
}

fn string(bytes: &mut &[u8]) -> Option<String> {
    let length = word(bytes)? as usize;

    Some(String::from_utf8_lossy(take(bytes, length)?).into_owned())
}

/// The snapshot's index when every stamp still matches, else `None`.
pub fn open(root: &Path) -> Option<View> {
    let file = Arc::new(File::open(root.join(".target/ctx/view.bin")).ok()?);
    let mut head = [0_u8; HEADER];
    file.read_exact_at(&mut head, 0).ok()?;

    if head[..16] != MAGIC[..] {
        return None;
    }

    let mut cursor = &head[16..];
    let fields: Vec<u64> = (0..16).map(|_| long(&mut cursor)).collect::<Option<_>>()?;
    let mut meta = vec![0_u8; usize::try_from(fields[1]).ok()?];
    file.read_exact_at(&mut meta, fields[0]).ok()?;
    let mut bytes = meta.as_slice();
    let count = word(&mut bytes)? as usize;
    let (mut paths, mut stamps, mut lens, mut lines) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());

    for _ in 0..count {
        let path = string(&mut bytes)?;
        stamps.push((path.clone(), (long(&mut bytes)?, long(&mut bytes)?)));
        paths.push(path);
        lens.push(real(&mut bytes)?);
        lines.push(word(&mut bytes)? as usize);
    }

    let avg = f64::from_bits(long(&mut bytes)?);
    let slen = f64::from_bits(long(&mut bytes)?);
    let mut crates = Vec::new();

    for _ in 0..word(&mut bytes)? {
        let (name, dir) = (string(&mut bytes)?, string(&mut bytes)?);
        let deps = (0..word(&mut bytes)?)
            .map(|_| string(&mut bytes))
            .collect::<Option<_>>()?;
        crates.push(Crate { name, dir, deps });
    }

    let mut dirs = Vec::new();

    for _ in 0..word(&mut bytes)? {
        dirs.push((string(&mut bytes)?, (long(&mut bytes)?, long(&mut bytes)?)));
    }

    if !same_stamps(root, &stamps) || !same_stamps(root, &dirs) {
        return None;
    }

    let map = |at: usize| DiskMap {
        file: Arc::clone(&file),
        table: fields[at],
        mask: fields[at + 1],
        blob: fields[at + 2],
        count: fields[at + 3] as usize,
    };
    let items = ItemsAt {
        file: Arc::clone(&file),
        table: fields[2],
        blob: fields[3],
    };

    Some(View::from_disk(
        root,
        paths,
        lens,
        lines,
        (avg, slen),
        crates,
        [map(4), map(8), map(12)],
        items,
    ))
}

/// Where a file's items sit in the snapshot.
pub struct ItemsAt {
    file: Arc<File>,
    table: u64,
    blob: u64,
}

impl ItemsAt {
    pub fn load(&self, fid: usize) -> Vec<super::ctx_walk::Item> {
        let mut span = [0_u8; 16];
        let read = self
            .file
            .read_exact_at(&mut span, self.table + fid as u64 * 8);
        let (from, to) = (
            u64::from_le_bytes(span[..8].try_into().unwrap_or_default()),
            u64::from_le_bytes(span[8..].try_into().unwrap_or_default()),
        );
        let mut buffer = vec![0_u8; usize::try_from(to.saturating_sub(from)).unwrap_or(0)];

        if read.is_err()
            || self
                .file
                .read_exact_at(&mut buffer, self.blob + from)
                .is_err()
        {
            return Vec::new();
        }

        decode_items(&buffer).unwrap_or_default()
    }
}
