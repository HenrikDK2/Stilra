use stilra_raster::IconKind;

use super::{
    DEFAULT_THEME, dirs,
    load::{self, Raster},
    lookup::{Search, Step},
    theme,
};

const SIZE: u32 = 48;
const THEMES: &[&str] = &[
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
    (IconKind::Download, "folder-download"),
    (IconKind::Headphones, "folder-music"),
    (IconKind::Picture, "folder-pictures"),
    (IconKind::Play, "folder-videos"),
    (IconKind::Trash, "user-trash"),
    (IconKind::Drive, "drive-harddisk"),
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
        let mut themes = theme::chain(THEMES, &dirs::icon_dirs());
        let pixmaps = dirs::pixmap_dirs();
        let mut symbols = Vec::new();

        for &(kind, name) in NAMES {
            let mut search = Search::named(name, SIZE);
            let mut budget = u32::MAX;
            let mut found = false;

            while let Step::Found(path) = search.step(&mut themes, &pixmaps, &mut budget) {
                if let Some(raster) = load::load(&path, SIZE) {
                    symbols.push((kind, raster));
                    found = true;
                    break;
                }
            }

            if !found {
                stilra_log::info!("icons", icon = name, "Using bundled raster icon");
            }
        }

        Self(symbols)
    }

    /// Premultiplied square artwork as (side, pixels).
    pub fn image(&self, kind: IconKind) -> Option<(usize, &[u32])> {
        let (_, raster) = self.0.iter().find(|(symbol, _)| *symbol == kind)?;
        Some((raster.side as usize, &raster.pixels))
    }
}
