use stilra_raster::IconKind;

use super::{DEFAULT_THEME, load::Raster, themes::Themes};

pub const ALL_SIDES: &[u32] = &[48, 64, 74, 92];
pub const LIST_SIDES: &[u32] = ALL_SIDES.split_at(1).0;
pub const TILE_SIDES: &[u32] = ALL_SIDES.split_at(1).1;
const SMALL: u32 = LIST_SIDES[0];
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
/// let worker = std::thread::spawn(stilra_icons_themes::FileSymbols::load);
/// let symbols = worker.join().unwrap();
/// let folder = symbols.image(stilra_raster::IconKind::Folder);
/// ```
pub struct FileSymbols(Vec<(IconKind, Raster)>);

impl FileSymbols {
    pub fn load() -> Self {
        Self::load_sizes(|_| LIST_SIDES)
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
        let mut themes = Themes::new(THEMES);
        let mut symbols = Vec::new();

        let wanted: Vec<(IconKind, &str, u32)> = NAMES
            .iter()
            .flat_map(|&(kind, name)| sizes(kind).iter().map(move |&side| (kind, name, side)))
            .collect();
        let names: Vec<(&str, u32)> = wanted.iter().map(|&(_, name, side)| (name, side)).collect();
        let mut found = wanted.iter().zip(themes.named_all(&names)).peekable();

        while let Some(&(&(kind, name, _), _)) = found.peek() {
            let first = symbols.len();

            while let Some((_, raster)) = found.next_if(|((next, ..), _)| *next == kind) {
                symbols.extend(raster.map(|raster| (kind, raster)));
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

#[test]
fn list_and_zoom_levels_select_the_shared_rasters() {
    assert_eq!(LIST_SIDES, [48]);
    assert_eq!(TILE_SIDES, [64, 74, 92]);
    let symbols = FileSymbols(
        ALL_SIDES
            .iter()
            .map(|&side| {
                (
                    IconKind::File,
                    Raster {
                        side,
                        pixels: vec![side; (side * side) as usize],
                    },
                )
            })
            .collect(),
    );
    for (wanted, size) in [(16, 48), (48, 48), (64, 64), (69, 74), (74, 74), (92, 92)] {
        let (side, pixels) = symbols.image_at(IconKind::File, wanted).unwrap();
        assert_eq!(side, size);
        assert_eq!(pixels.len(), size * size);
    }
}
