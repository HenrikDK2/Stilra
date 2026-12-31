pub mod geometry;
pub mod place;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use files_core::EntryId;
use files_ops::fileops::Kind;
use stilra_app::{
    keymap,
    ui::{Text, TextEdit},
    wl::KeyEvent,
};

pub use place::{ListingView, place_new};

pub struct NameEdit {
    pub path: PathBuf,
    /// Live entry being renamed or created so row index stays valid across reloads/sorts.
    pub target: Option<EntryId>,
    /// Stand-in entry that holds the new item's sorted place while its name is edited.
    pub placeholder: Option<EntryId>,
    /// `Rename` for an existing row, otherwise the item kind to create.
    pub create: Kind,
    pub edit: TextEdit,
}

/// Up, Down, Home and End move between the wrapped lines of a grid caption edit.
pub fn wrapped_motion(edit: &mut TextEdit, text: &mut Text, event: KeyEvent) -> bool {
    if event.mods.alt() || event.mods.logo() || event.mods.ctrl() {
        return false;
    }

    let extend = event.mods.shift();

    match event.sym {
        keymap::UP => edit.move_vertical(text, false, extend),
        keymap::DOWN => edit.move_vertical(text, true, extend),
        keymap::HOME => edit.move_line_edge(text, false, extend),
        keymap::END => edit.move_line_edge(text, true, extend),
        _ => false,
    }
}
