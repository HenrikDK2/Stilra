//! Snapshot cache ownership and per-record version under the loader lock.
//! A cache hit can update recency without changing the version.
use super::*;
use std::sync::Arc;

/// Independent, single-use disk read. The file is opened by [Self::read].
pub struct TileRead {
    key: Key,
    path: PathBuf,
    size: (usize, usize),
    owner: Arc<()>,
    version: Option<u64>,
}

/// A validated payload still awaiting a cache ownership check.
pub struct ReadTile {
    plan: TileRead,
    file: File,
    tile: Tile,
}

impl TileRead {
    pub fn read(self) -> io::Result<ReadTile> {
        let mut file = open_regular(&self.path)?;
        let tile = read_tile(&mut file, self.size)?;
        Ok(ReadTile {
            plan: self,
            file,
            tile,
        })
    }
}

impl DiskCache {
    pub fn plan(&self, key: Key, size: (usize, usize)) -> TileRead {
        TileRead {
            key,
            path: key.path(&self.root),
            size,
            owner: self.owner.clone(),
            version: self.index.get(&key).map(|r| r.version),
        }
    }

    /// Reject stale handles. A read-only process cannot inspect the writer's
    /// index, so it checks the opened inode against the currently named file.
    pub fn accept(&mut self, read: ReadTile) -> Option<Tile> {
        let ReadTile { plan, file, tile } = read;
        let key = plan.key;
        if !Arc::ptr_eq(&self.owner, &plan.owner)
            || self.index.get(&key).map(|r| r.version) != plan.version
        {
            return None;
        }

        if self.writer.is_none() {
            let opened = file.metadata().ok()?;
            let current = fs::metadata(plan.path).ok()?;
            if (opened.dev(), opened.ino()) != (current.dev(), current.ino()) {
                return None;
            }
        }
        self.touch(key);
        Some(tile)
    }
}
fn read_vectored_exact(
    reader: &mut impl Read,
    mut first: &mut [u8],
    mut second: &mut [u8],
) -> io::Result<()> {
    while !first.is_empty() || !second.is_empty() {
        let first_empty = first.is_empty();
        let second_empty = second.is_empty();
        let read = {
            let mut slices = [IoSliceMut::new(first), IoSliceMut::new(second)];
            let active: &mut [IoSliceMut<'_>] = if first_empty {
                &mut slices[1..]
            } else if second_empty {
                &mut slices[..1]
            } else {
                &mut slices[..]
            };
            reader.read_vectored(active)
        };
        match read {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "short thumbnail tile read",
                ));
            }
            Ok(n) => {
                let take_first = n.min(first.len());
                first = &mut first[take_first..];
                let take_second = (n - take_first).min(second.len());
                second = &mut second[take_second..];
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub(super) fn read_tile(file: &mut File, size: (usize, usize)) -> io::Result<Tile> {
    let count = crate::dimensions(size.0, size.1).map_err(io::Error::other)?;
    let mut pixels = vec![0; count].into_boxed_slice();
    let bytes = pixel_bytes_mut(&mut pixels);
    let mut prefix = [0; HEADER_BYTES as usize];
    read_vectored_exact(file, &mut prefix, bytes)?;

    let source_pixels = u32::from_le_bytes(prefix[12..].try_into().expect("four bytes")) as usize;

    if prefix != header(size, source_pixels)
        || !(1..=stilra_image_api::MAX_PIXELS).contains(&source_pixels)
    {
        return Err(io::Error::other("invalid thumbnail tile"));
    }

    Ok(Tile {
        size,
        pixels,
        source_pixels,
    })
}
