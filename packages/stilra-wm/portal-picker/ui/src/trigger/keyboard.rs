//! XDG uses XKB names, while wm binds physical evdev codes on the US layout.
//! Keep the physical code whenever a name is missing or ambiguous.
use std::{collections::HashMap, sync::LazyLock};
use stilra_keymap::{Keymap, Modifier, ModifierState, US_XKB, keysyms};

const KEY_LIMIT: u32 = 768;

struct PhysicalKeys {
    names: HashMap<u32, &'static str>,
    codes: HashMap<u32, u32>,
}

static KEYS: LazyLock<PhysicalKeys> = LazyLock::new(|| {
    let mut names = HashMap::new();
    let mut codes = HashMap::new();
    let Ok(map) = Keymap::parse(US_XKB) else {
        stilra_log::error!("portal-picker", "bundled US layout does not parse");
        return PhysicalKeys { names, codes };
    };

    // Prefer unshifted names, but resolve shifted punctuation and keypad aliases too.
    for mask in [
        0,
        map.modifier_mask(Modifier::Shift),
        map.modifier_mask(Modifier::NumLock),
    ] {
        let state = ModifierState {
            depressed: mask,
            ..ModifierState::default()
        };
        for code in 1..KEY_LIMIT {
            let Some(lookup) = map.lookup(code, &state) else {
                continue;
            };
            if mask == 0
                && let Some(name) = keysyms::name(lookup.keysym)
            {
                names.insert(code, name);
            }
            codes.entry(lookup.keysym).or_insert(code);
        }
    }

    // Some XKB maps reuse F13..F24 as multimedia keys, or alias them elsewhere.
    for number in 13..=24 {
        codes.insert(keysyms::F1 + number - 1, 183 + number - 13);
    }

    if let Some(mic_mute) = keysyms::from_name("XF86AudioMicMute") {
        codes.insert(mic_mute, 248);
    }
    PhysicalKeys { names, codes }
});

fn code_for(name: &str) -> Option<u32> {
    let sym = keysyms::from_name(name)?;
    KEYS.codes.get(&sym).copied()
}

/// XDG name to store, falling back to wm's code<N> spelling.
pub(crate) fn physical_key(code: u32) -> Option<String> {
    match code {
        0 | KEY_LIMIT.. | 0x110..=0x117 => None,
        104 => Some("Page_Up".into()),
        109 => Some("Page_Down".into()),
        183..=194 => Some(format!("F{}", code - 183 + 13)),
        _ => Some(match KEYS.names.get(&code) {
            Some(&name) if code_for(name) == Some(code) => name.to_owned(),
            _ => format!("code{code}"),
        }),
    }
}

/// A trigger may be app-supplied, captured, or loaded from the previous session.
pub(super) fn resolve(name: &str) -> (String, String) {
    let lower = name.to_ascii_lowercase();
    let title = match lower.as_str() {
        "page-up" | "page_up" | "pageup" | "pgup" | "prior" => "Page Up",
        "page-down" | "page_down" | "pagedown" | "pgdn" | "next" => "Page Down",
        _ => {
            if let Some(code) = code_for(name) {
                return (format!("code{code}"), physical_title(code));
            }

            // Preserve wm aliases, raw evdev codes and unknown-name rejection.
            let shown = match lower
                .strip_prefix("code")
                .and_then(|n| n.parse::<u32>().ok())
            {
                Some(code) => physical_title(code),
                None => title(name),
            };
            return (lower, shown);
        }
    };

    (lower, title.into())
}

/// Approval must describe what wm will consume, even for a numeric code
/// or a shifted alias such as "exclam" requested without Shift.
fn physical_title(code: u32) -> String {
    if let Some((_, _, name)) = super::BUTTONS.iter().find(|(button, _, _)| *button == code) {
        return (*name).into();
    }

    match code {
        104 => "Page Up".into(),
        109 => "Page Down".into(),
        183..=194 => format!("F{}", code - 183 + 13),
        71..=73 => format!("Numpad {}", code - 71 + 7),
        75..=77 => format!("Numpad {}", code - 75 + 4),
        79..=81 => format!("Numpad {}", code - 79 + 1),
        82 => "Numpad 0".into(),
        83 => "Numpad decimal".into(),
        _ => KEYS
            .names
            .get(&code)
            .map_or_else(|| format!("Key {code}"), |name| title(name)),
    }
}

fn title(name: &str) -> String {
    if let Some(key) = name.strip_prefix("KP_") {
        return format!("Numpad {}", key.replace('_', " "));
    }

    if let Some(text) = keysyms::from_name(name).and_then(keysyms::to_char)
        && !text.is_control()
        && !text.is_whitespace()
    {
        return text.to_ascii_uppercase().to_string();
    }

    match name {
        "XF86AudioMute" => "Mute".into(),
        "XF86AudioMicMute" => "Mic mute".into(),
        "XF86AudioRaiseVolume" => "Volume up".into(),
        "XF86AudioLowerVolume" => "Volume down".into(),
        "XF86MonBrightnessUp" => "Brightness up".into(),
        "XF86MonBrightnessDown" => "Brightness down".into(),
        _ => name.trim_start_matches("XF86").replace('_', " "),
    }
}
