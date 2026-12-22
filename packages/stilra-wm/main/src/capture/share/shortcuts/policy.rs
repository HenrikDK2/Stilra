//! Register one match rule per shortcut. Only registration needs to examine
//! concrete chords for conflicts with the compositor's exact bindings.
use wm_core::{config::Combo, keymap::Mods};

#[derive(Clone, Copy)]
pub(super) struct Policy {
    required: Combo,
    optional: Mods,
    pub(super) num: bool,
}

impl Policy {
    pub(super) fn parse(text: &str, binding: Mods) -> Option<Self> {
        let mut parts = text.split('+');
        let key = parts.next_back()?;
        let mut chord = Vec::new();
        let mut optional = Mods::NONE;
        let mut any = false;
        let mut num = false;
        for part in parts {
            if part.eq_ignore_ascii_case("num") {
                if num {
                    return None;
                }
                num = true;
            } else if part == "any" {
                if any {
                    return None;
                }
                any = true;
            } else if let Some(name) = part.strip_prefix('?') {
                let bit = Mods::from_name(name, binding)?;
                if optional.contains(bit) {
                    return None;
                }
                optional |= bit;
            } else {
                chord.push(part);
            }
        }
        chord.push(key);
        let chord = chord.join("+");
        let required =
            Combo::parse(&chord, binding).or_else(|| Combo::parse_button(&chord, binding))?;
        if required.modifiers.contains(optional) || (any && optional != Mods::NONE) {
            return None;
        }
        if any {
            let all = Mods::CTRL | Mods::ALT | Mods::SHIFT | Mods::SUPER;
            optional = Mods::from_xkb(all.xkb() & !required.modifiers.xkb());
        }
        Some(Self {
            required,
            optional,
            num,
        })
    }

    pub(super) fn matches(self, input: Combo) -> bool {
        self.required.key == input.key
            && input.modifiers.xkb() & !self.optional.xkb() == self.required.modifiers.xkb()
    }

    pub(super) fn overlaps(self, other: Self) -> bool {
        // The smallest possible common chord must include both required sets.
        let union = Combo {
            key: self.required.key,
            modifiers: self.required.modifiers | other.required.modifiers,
        };
        self.matches(union) && other.matches(union)
    }

    pub(super) fn conflicts(self, mut reserved: impl FnMut(Combo) -> bool) -> bool {
        let mask = self.optional.xkb();
        let mut subset = mask;
        loop {
            if reserved(Combo {
                key: self.required.key,
                modifiers: self.required.modifiers | Mods::from_xkb(subset),
            }) {
                return true;
            }
            if subset == 0 {
                return false;
            }
            subset = (subset - 1) & mask;
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    fn rule(text: &str) -> Policy {
        Policy::parse(text, Mods::SUPER).unwrap()
    }

    #[stilra_unit::test]
    fn all_modifier_subsets_and_required_bits() {
        for bits in 0..16 {
            let mut modifiers = Mods::NONE;
            for (i, bit) in [Mods::CTRL, Mods::ALT, Mods::SHIFT, Mods::SUPER]
                .into_iter()
                .enumerate()
            {
                if bits & (1 << i) != 0 {
                    modifiers |= bit;
                }
            }
            let input = Combo {
                key: 275,
                modifiers,
            };
            assert_eq!(rule("btn_side").matches(input), bits == 0);
            assert_eq!(rule("ctrl+btn_side").matches(input), bits == 1);
            assert_eq!(
                rule("ctrl+?shift+btn_side").matches(input),
                matches!(bits, 1 | 5)
            );
            assert_eq!(rule("ctrl+any+btn_side").matches(input), bits & 1 != 0);
            assert!(rule("any+btn_side").matches(input));
            assert!(!rule("any+btn_extra").matches(input));
        }
    }

    #[stilra_unit::test]
    fn overlap_and_reserved_combinations() {
        let a = rule("ctrl+?shift+btn_side");
        assert!(a.overlaps(rule("shift+?ctrl+btn_side")));
        assert!(!a.overlaps(rule("shift+btn_side")));
        assert!(a.conflicts(|c| c.modifiers == Mods::CTRL | Mods::SHIFT));
        assert!(Policy::parse("any+btn_left", Mods::SUPER).is_none());
        assert!(Policy::parse("?ctrl+btn_right", Mods::SUPER).is_none());
        assert!(Policy::parse("ctrl+?ctrl+btn_side", Mods::SUPER).is_none());
    }
}
