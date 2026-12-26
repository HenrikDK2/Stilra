//! Decoded wallpaper files that more than one step needs: decoded ahead of the first output,
//! or shared by the outputs that open on the same file.

use crate::{Error, Image, Mode};
use std::{
    io::Read,
    path::{Path, PathBuf},
    thread::JoinHandle,
};
use stilra_sys::{file_map::FileStamp, fs::open_regular_follow_links};

/// One decoded file.
pub(crate) struct Decoded {
    path: PathBuf,
    /// The version of the file that was decoded.
    stamp: FileStamp,
    image: Image,
}

pub(crate) struct Placement {
    pub width: usize,
    pub height: usize,
    pub mode: Mode,
    pub color: u32,
}

/// Holds at most one decoded file; [`Pictures::forget`] frees it.
///
/// ```no_run
/// let mut pictures = stilra_image_wallpaper::Pictures::ahead("wall.png".into());
/// pictures.forget();
/// ```
#[derive(Default)]
pub struct Pictures {
    ahead: Option<(PathBuf, JoinHandle<Result<Decoded, String>>)>,
    kept: Option<Decoded>,
    /// Files decoded on demand, for tests that count the work.
    #[cfg(test)]
    decodes: usize,
}

impl Pictures {
    /// Start decoding `path` now, before anything asks for it.
    pub fn ahead(path: PathBuf) -> Self {
        let file = path.clone();
        let worker = std::thread::Builder::new()
            .name("wallpaper-ahead".into())
            .spawn(move || decode(&file));

        Self {
            ahead: worker.ok().map(|worker| (path, worker)),
            ..Self::default()
        }
    }

    /// Free the decoded file. A decode still running ends unused.
    pub fn forget(&mut self) {
        self.ahead = None;
        self.kept = None;
    }

    /// The pixels of `path`: already decoded, or decoded now.
    pub(crate) fn decode(&mut self, path: &Path) -> Result<Decoded, String> {
        let decoded = match self.take(path) {
            Some(decoded) => decoded,
            None => {
                #[cfg(test)]
                {
                    self.decodes += 1;
                }
                decode(path)?
            }
        };
        stilra_trace::profile::phase("wallpaper:decoded");

        Ok(decoded)
    }

    /// Place a picture on an output; with `keep` its decoded pixels stay for the next one.
    pub(crate) fn place(
        &mut self,
        picture: Decoded,
        keep: bool,
        placement: Placement,
    ) -> Result<Vec<u32>, Error> {
        let Placement {
            width,
            height,
            mode,
            color,
        } = placement;
        let _place = stilra_trace::profile::span!(
            "wallpaper-place",
            [
                picture.image.pixels.capacity() as u64 * 4,
                width as u64 * height as u64 * 4,
                mode as u64,
                0
            ]
        );

        if keep {
            let pixels = crate::render(Some(&picture.image), width, height, mode, color);
            self.kept = Some(picture);
            pixels
        } else {
            stilra_image_render::render_owned(picture.image, width, height, mode, color)
        }
    }

    /// The decoded pixels of `path`, when they match the file as it is now.
    fn take(&mut self, path: &Path) -> Option<Decoded> {
        if let Some((file, worker)) = self.ahead.take()
            && file == path
        {
            self.kept = worker.join().ok().and_then(Result::ok);
        }

        let kept = self.kept.take()?;
        let current = open_regular_follow_links(path)
            .and_then(|file| FileStamp::of(&file))
            .ok()?;

        (kept.path == path && kept.stamp == current).then_some(kept)
    }
}

fn decode(path: &Path) -> Result<Decoded, String> {
    let (stamp, bytes) = {
        let _read = stilra_trace::profile::span!("service:image-read");
        read(path).map_err(|error| error.to_string())?
    };
    let _decode = stilra_trace::profile::span!(
        "wallpaper-decode",
        [bytes.len() as u64, bytes.capacity() as u64, 0, 0]
    );

    Ok(Decoded {
        path: path.to_owned(),
        stamp,
        image: crate::decode(&bytes)?,
    })
}

const MAX_BYTES: u64 = 64 * 1024 * 1024;

// SEC: configured_files_are_regular_and_bounded covers both decode and reload.
pub(crate) fn read(path: &Path) -> std::io::Result<(FileStamp, Vec<u8>)> {
    let file = open_regular_follow_links(path)?;
    let stamp = FileStamp::of(&file)?;
    let too_large =
        || std::io::Error::new(std::io::ErrorKind::InvalidData, "wallpaper exceeds 64 MiB");
    if file.metadata()?.len() > MAX_BYTES {
        return Err(too_large());
    }

    let mut bytes = Vec::new();
    (&file).take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(too_large());
    }
    if FileStamp::of(&file)? != stamp {
        return Err(std::io::Error::other("wallpaper changed while reading"));
    }
    Ok((stamp, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_test::Sandbox;

    fn paint(path: &Path, red: u8) {
        let mut bytes = b"P6\n4 2\n255\n".to_vec();
        bytes.extend((0..8).flat_map(|i| [red, i, 0]));
        // A new inode, as every editor and atomic writer leaves.
        let staged = path.with_extension("new");
        std::fs::write(&staged, bytes).unwrap();
        std::fs::rename(staged, path).unwrap();
    }

    fn fill(pictures: &mut Pictures, path: &Path, keep: bool, size: (usize, usize)) -> Vec<u32> {
        let picture = pictures.decode(path).unwrap();
        let placement = Placement {
            width: size.0,
            height: size.1,
            mode: Mode::Fill,
            color: 0,
        };

        pictures.place(picture, keep, placement).unwrap()
    }

    #[test]
    fn outputs_opening_on_one_file_decode_it_once_and_keep_nothing() {
        let home = Sandbox::new("pictures-shared");
        let path = home.join("wall.ppm");
        paint(&path, 200);
        // The same size, a crop and a resample.
        let sizes = [(4, 2), (2, 2), (3, 5)];

        let mut shared = Pictures::default();
        for (index, size) in sizes.into_iter().enumerate() {
            let keep = index + 1 < sizes.len();
            let alone = fill(&mut Pictures::default(), &path, false, size);
            assert_eq!(fill(&mut shared, &path, keep, size), alone, "{size:?}");
        }
        assert_eq!(shared.decodes, 1);
        assert!(shared.kept.is_none(), "the last output frees the picture");

        fill(&mut shared, &path, true, (4, 2));
        shared.forget();
        assert!(shared.kept.is_none());
    }

    #[test]
    fn a_picture_decoded_ahead_is_used_only_while_the_file_is_unchanged() {
        let home = Sandbox::new("pictures-ahead");
        let path = home.join("wall.ppm");
        let other = home.join("other.ppm");
        paint(&path, 200);
        paint(&other, 90);

        let mut ahead = Pictures::ahead(path.clone());
        assert_eq!(fill(&mut ahead, &path, false, (4, 2))[0], 0xffc8_0000);
        assert_eq!(ahead.decodes, 0);

        let mut ahead = Pictures::ahead(path.clone());
        assert_eq!(fill(&mut ahead, &other, false, (4, 2))[0], 0xff5a_0000);
        assert_eq!(ahead.decodes, 1, "another file never borrows the pixels");

        let mut ahead = Pictures::default();
        fill(&mut ahead, &path, true, (4, 2));
        paint(&path, 10);
        assert_eq!(fill(&mut ahead, &path, false, (4, 2))[0], 0xff0a_0000);
        assert_eq!(ahead.decodes, 2);

        let mut ahead = Pictures::ahead(home.join("missing.ppm"));
        assert!(ahead.decode(&home.join("missing.ppm")).is_err());
    }
}

#[test]
fn configured_files_are_regular_and_bounded() {
    let dir = stilra_test::Sandbox::new("wallpaper-bounds");
    let path = dir.join("large.ppm");
    let mut file = std::fs::File::create(&path).unwrap();
    std::io::Write::write_all(&mut file, b"P6\n1 1\n255\nabc").unwrap();
    file.set_len(MAX_BYTES + 1).unwrap();
    assert_eq!(
        read(&path).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert!(read(Path::new("/dev/null")).is_err());
    let mut list = crate::Playlist::new(None, Mode::Fill, 0, true);
    list.last = Some(path);
    assert!(list.reload_last(1, 1).is_none());
}
