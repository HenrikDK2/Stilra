use crate::{keymap, ui::TextEdit, wl::KeyEvent};

/// Apply a single-line editing key. Returns whether the field consumed it.
///
/// ```ignore
/// if stilra_app::text_field::key(&mut edit, event) {
///     damage.add(field);
/// }
/// ```
pub fn key(edit: &mut TextEdit, event: KeyEvent) -> bool {
    let word = event.mods.ctrl();
    let extend = event.mods.shift();

    if event.mods.alt() || event.mods.logo() {
        return false;
    }

    match event.sym {
        keymap::HOME | keymap::END => edit.boundary(event.sym == keymap::END, extend),
        keymap::LEFT | keymap::RIGHT => edit.arrow(event.sym == keymap::RIGHT, word, extend),
        keymap::BACKSPACE | keymap::DELETE => edit.delete(event.sym == keymap::DELETE, word),
        0x61 | 0x41 if word => edit.select_all(),
        _ => {
            let Some(ch) = event.text.filter(|ch| !word && !ch.is_control()) else {
                return false;
            };

            edit.insert(ch);
        }
    }

    edit.restart_caret(crate::wl::monotonic_ns());

    true
}
