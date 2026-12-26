//! Theme artwork for the first view, loaded on its own thread beside the listing.

use super::Loaded;

pub use stilra_icons_themes::FileArt;

/// Sides of theme art loaded per type: list rows, and the 64/74/92 px tiles.
pub const LIST_SIDES: &[u32] = &[48];
pub const TILE_SIDES: &[u32] = &[64, 74, 92];
pub const ALL_SIDES: &[u32] = &[48, 64, 74, 92];

/// What a type key resolved to; `art` is absent when the theme has none.
pub struct TypeArt {
    pub key: String,
    pub category: stilra_desktop_entries::FileCategory,
    pub art: Option<stilra_icons_themes::FileArt>,
}

/// The shared MIME database, loaded once for this process.
fn globs() -> &'static stilra_desktop_entries::MimeGlobs {
    static GLOBS: std::sync::OnceLock<stilra_desktop_entries::MimeGlobs> =
        std::sync::OnceLock::new();
    GLOBS.get_or_init(stilra_desktop_entries::MimeGlobs::installed)
}

fn resolve_types(keys: Vec<String>, sides: &[u32]) -> Vec<TypeArt> {
    let globs = globs();
    let types: Vec<_> = keys
        .iter()
        .map(|key| {
            // `.ext` keys stand for any file with that extension.
            let name: std::borrow::Cow<'_, str> = if key.starts_with('.') && key.len() > 1 {
                format!("x{key}").into()
            } else {
                key.as_str().into()
            };
            globs.file_type(&name)
        })
        .collect();
    let chains: Vec<_> = types.iter().map(|kind| kind.icons.clone()).collect();
    let mut art = stilra_icons_themes::FileArt::load(&chains, sides);

    keys.into_iter()
        .zip(types)
        .enumerate()
        .map(|(index, (key, kind))| TypeArt {
            key,
            category: kind.category,
            art: art
                .iter()
                .position(|(chain, _)| *chain == index)
                .map(|found| art.swap_remove(found).1),
        })
        .collect()
}

/// What a file-type batch is for, returned with its result.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Drawn in the first frame, which waits for it.
    Gate,
    /// Drawn in the current view.
    Show,
    /// Other sides for a later view change; nothing to repaint.
    Spare,
}

/// Work for the icon threads. Theme symbols and the first listing's file types
/// are requested at startup so the first frame already draws the installed theme.
pub enum IconTask {
    Symbols,
    Tiles,
    /// Types lookup keys (`.ext` or a whole name) and resolves their icon art at `sides`.
    Types(Vec<String>, &'static [u32], Need),
}

impl IconTask {
    pub fn run(self) -> Loaded {
        match self {
            Self::Symbols => {
                let symbols = stilra_icons_themes::FileSymbols::load();
                // Ready before the listing asks for its types.
                globs();
                Loaded::FileSymbols(symbols)
            }
            Self::Tiles => Loaded::TileSymbols(stilra_icons_themes::FileSymbols::load_tiles()),
            Self::Types(keys, sides, need) => Loaded::FileTypes(resolve_types(keys, sides), need),
        }
    }
}
