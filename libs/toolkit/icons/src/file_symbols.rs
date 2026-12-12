use stilra_raster::IconKind;

use super::{
    DEFAULT_THEME, dirs,
    load::{self, Raster},
    lookup::{Search, Step},
    theme,
};

const SMALL: u32 = 48;
const TILE_SIDES: &[u32] = &[64, 74, 92];
pub(crate) const THEMES: &[&str] = &[
    DEFAULT_THEME,
    "Papirus",
    "Adwaita",
    "breeze-dark",
    "breeze",
    "Breeze",
];
const NAMES: &[(IconKind, &str)] = &[
    (IconKind::Home, "user-home"),
    (IconKind::Monitor, "user-desktop"),
    (IconKind::Folder, "folder"),
    (IconKind::File, "text-x-generic"),
    (IconKind::Executable, "application-x-executable"),
    (IconKind::ArchiveFile, "package-x-generic"),
    (IconKind::VideoFile, "video-x-generic"),
    (IconKind::AudioFile, "audio-x-generic"),
    (IconKind::ImageFile, "image-x-generic"),
    (IconKind::TextFile, "text-x-generic"),
    (IconKind::Download, "folder-download"),
    (IconKind::Headphones, "folder-music"),
    (IconKind::Picture, "folder-pictures"),
    (IconKind::Play, "folder-videos"),
    (IconKind::Trash, "user-trash"),
    (IconKind::Drive, "drive-harddisk"),
    (IconKind::Phone, "phone"),
    (IconKind::UsbDrive, "drive-removable-media"),
    (IconKind::Camera, "camera-photo"),
];

/// Theme artwork for file views and their sidebars. Missing artwork uses the
/// caller's built-in glyph. Load on a worker and share across frames.
///
/// ```no_run
/// let worker = std::thread::spawn(stilra_icons::FileSymbols::load);
/// let symbols = worker.join().unwrap();
/// let folder = symbols.image(stilra_raster::IconKind::Folder);
/// ```
pub struct FileSymbols(Vec<(IconKind, Raster)>);

impl FileSymbols {
    pub fn load() -> Self {
        Self::load_sizes(|_| &[SMALL])
    }

    /// Loads the larger folder artwork needed by a tile view.
    pub fn load_tiles() -> Self {
        Self::load_sizes(|kind| match kind {
            IconKind::Monitor
            | IconKind::Folder
            | IconKind::Download
            | IconKind::Headphones
            | IconKind::Picture
            | IconKind::Play
            | IconKind::File
            | IconKind::Executable
            | IconKind::ArchiveFile
            | IconKind::VideoFile
            | IconKind::AudioFile
            | IconKind::ImageFile
            | IconKind::TextFile => TILE_SIDES,
            _ => &[],
        })
    }

    fn load_sizes(sizes: impl Fn(IconKind) -> &'static [u32]) -> Self {
        let mut themes = theme::chain(THEMES, &dirs::icon_dirs());
        let pixmaps = dirs::pixmap_dirs();
        let mut symbols = Vec::new();

        for &(kind, name) in NAMES {
            let resolutions = sizes(kind);

            if resolutions.is_empty() {
                continue;
            }

            let first = symbols.len();

            for &side in resolutions {
                let mut search = Search::named(name, side);
                let mut budget = u32::MAX;

                while let Step::Found(path) = search.step(&mut themes, &pixmaps, &mut budget) {
                    if let Some(raster) = load::load(&path, side) {
                        symbols.push((kind, raster));
                        break;
                    }
                }
            }

            if first == symbols.len() {
                stilra_log::info!("icons", icon = name, "Using bundled raster icon");
            }
        }

        Self(symbols)
    }

    /// Adds artwork loaded separately, such as tile variants.
    pub fn extend(&mut self, symbols: Self) {
        self.0.extend(symbols.0);
    }

    /// Premultiplied square artwork as (side, pixels).
    pub fn image(&self, kind: IconKind) -> Option<(usize, &[u32])> {
        let (_, raster) = self
            .0
            .iter()
            .find(|(symbol, raster)| *symbol == kind && raster.side == SMALL)?;
        Some((raster.side as usize, &raster.pixels))
    }

    /// Picks the closest loaded artwork to a physical destination side.
    pub fn image_at(&self, kind: IconKind, side: u32) -> Option<(usize, &[u32])> {
        if side <= SMALL {
            return self.image(kind);
        }

        let (_, raster) = self
            .0
            .iter()
            .filter(|(symbol, _)| *symbol == kind)
            .min_by_key(|(_, raster)| (raster.side.abs_diff(side), raster.side < side))?;

        Some((raster.side as usize, &raster.pixels))
    }
}
