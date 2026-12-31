//! XDG modifiers are required. A question mark allows an extra modifier;
//! ANY permits every additional modifier without weakening required ones.
pub(crate) const MODIFIERS: [(&str, &str, &str); 4] = [
    ("CTRL", "ctrl", "Ctrl"),
    ("ALT", "alt", "Alt"),
    ("SHIFT", "shift", "Shift"),
    ("LOGO", "super", "Super"),
];

#[derive(Default, Clone, Copy)]
pub(crate) struct Modifiers {
    pub required: [bool; 4],
    pub allowed: [bool; 4],
    pub any: bool,
    num: bool,
}

impl Modifiers {
    pub fn parse(text: &str) -> Option<(Self, &str)> {
        let mut parts = text.split('+');
        let key = parts.next_back().filter(|key| !key.is_empty())?;
        let mut mods = Self::default();
        for part in parts {
            if part.eq_ignore_ascii_case("NUM") && !mods.num {
                mods.num = true;
            } else if part.eq_ignore_ascii_case("ANY") && !mods.any {
                mods.any = true;
            } else {
                let name = part.strip_prefix('?').unwrap_or(part);
                let i = MODIFIERS
                    .iter()
                    .position(|(xdg, _, _)| xdg.eq_ignore_ascii_case(name))?;
                if mods.required[i] || mods.allowed[i] {
                    return None;
                }
                if part.starts_with('?') {
                    mods.allowed[i] = true;
                } else {
                    mods.required[i] = true;
                }
            }
        }
        if mods.any && mods.allowed.contains(&true) {
            return None;
        }
        Some((mods, key))
    }

    pub fn trigger(self, key: &str) -> String {
        let mut parts = Vec::new();
        for (i, (name, _, _)) in MODIFIERS.iter().enumerate() {
            if self.required[i] {
                parts.push(name.to_string());
            } else if self.allowed[i] {
                parts.push(format!("?{name}"));
            }
        }
        if self.num {
            parts.push("NUM".into());
        }
        if self.any {
            parts.push("ANY".into());
        }
        parts.push(key.into());
        parts.join("+")
    }

    pub(super) fn describe(self) -> (Vec<String>, Vec<String>) {
        let mut combo = Vec::new();
        let mut description = Vec::new();
        for (i, (_, wm, label)) in MODIFIERS.iter().enumerate() {
            if self.required[i] {
                combo.push(wm.to_string());
                description.push(label.to_string());
            }
        }
        if self.num {
            combo.push("num".into());
            description.push("Num".into());
        }
        if self.any {
            combo.push("any".into());
            description.push("Any extras".into());
        }
        for (i, (_, wm, label)) in MODIFIERS.iter().enumerate() {
            if self.allowed[i] {
                combo.push(format!("?{wm}"));
                description.push(format!("[{label}]"));
            }
        }
        (combo, description)
    }
}
