//! Trigger capture. Captured modifiers are required. The editor can allow extras.
use crate::{
    trigger::{BUTTONS, physical_key},
    ui::input::Key,
};
use stilra_wlclient::{BUTTON_LEFT, BUTTON_RIGHT, KeyMods};

/// A modifier by itself must leave the recorder listening for the chord.
pub fn capture(key: &Key) -> Option<String> {
    if matches!(key.sym, 0xffe1..=0xffee | 0xfe03 | 0xfe11) {
        return None;
    }

    Some(chord(key.mods, &physical_key(key.code)?))
}

/// Bare primary clicks stay with the dialog and cannot become global shortcuts.
pub fn button(code: u32, mods: KeyMods) -> Option<String> {
    if matches!(code, BUTTON_LEFT | BUTTON_RIGHT) && mods.held() == KeyMods::NONE {
        return None;
    }

    let (_, name, _) = BUTTONS.iter().find(|(button, _, _)| *button == code)?;
    Some(chord(mods, name))
}

fn chord(mods: KeyMods, name: &str) -> String {
    let mut trigger = String::new();

    for (held, modifier) in [
        (mods.ctrl(), "CTRL+"),
        (mods.alt(), "ALT+"),
        (mods.shift(), "SHIFT+"),
        (mods.logo(), "LOGO+"),
    ] {
        if held {
            trigger.push_str(modifier);
        }
    }

    trigger.push_str(name);
    trigger
}

#[cfg(test)]
mod tests;
