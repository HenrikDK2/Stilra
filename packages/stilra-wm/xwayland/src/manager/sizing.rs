//! X11 placement hints. Property deletion and malformed replacements revoke
//! the corresponding hint without disturbing independent properties.

use super::{Atoms, Metadata, Window};
use wm_output::scale::Scale;

const P_MIN_SIZE: u32 = 1 << 4;
const P_MAX_SIZE: u32 = 1 << 5;
const MWM_HINTS_FUNCTIONS: u32 = 1;
const MWM_FUNC_ALL: u32 = 1;
const MWM_FUNC_RESIZE: u32 = 2;

/// What a window's properties say about where it belongs and whether it has one size.
#[derive(Default)]
pub(super) struct Hints {
    dialog: bool,
    pub(super) modal: bool,
    /// The one size the window accepts.
    fixed: Option<(i32, i32)>,
    no_resize: bool,
}

impl Window {
    /// Client-drawn frame (shadow) extents, X units (left, right, top, bottom).
    pub fn extents(&self) -> Option<[i32; 4]> {
        self.gtk_extents.or(self.net_extents)
    }

    pub(super) fn update_sizing(
        &mut self,
        atoms: &Atoms,
        atom: u32,
        value: Option<Metadata<'_>>,
    ) -> bool {
        let hints = &mut self.hints;
        let old = (hints.dialog, hints.fixed, hints.no_resize);
        if atom == atoms.normal_hints {
            hints.fixed = match value {
                Some(Metadata::NormalHints {
                    flags,
                    minimum,
                    maximum,
                    ..
                }) if flags & (P_MIN_SIZE | P_MAX_SIZE) == P_MIN_SIZE | P_MAX_SIZE
                    && minimum == maximum
                    && u16::try_from(minimum.0).is_ok_and(|w| w > 0)
                    && u16::try_from(minimum.1).is_ok_and(|h| h > 0) =>
                {
                    Some(minimum)
                }
                _ => None,
            };
        } else if atom == atoms.motif {
            // With ALL, the listed functions are exclusions. Decoration flags
            // alone (common on borderless games) say nothing about resizing.
            hints.no_resize = matches!(value, Some(Metadata::MotifHints { flags, functions, .. })
                if flags & MWM_HINTS_FUNCTIONS != 0
                    && (functions & MWM_FUNC_ALL != 0) == (functions & MWM_FUNC_RESIZE != 0));
        } else if let Some(Metadata::WindowTypes(types)) = value {
            let dialogs = [
                atoms.dialog,
                atoms.utility,
                atoms.splash,
                atoms.toolbar,
                atoms.menu,
                atoms.dropdown_menu,
                atoms.popup_menu,
                atoms.tooltip,
                atoms.combo,
            ];
            // EWMH orders types from most specific to fallback.
            hints.dialog = types
                .iter()
                .find(|t| *t == atoms.normal || dialogs.contains(t))
                .is_some_and(|t| t != atoms.normal);
        } else {
            hints.dialog = false;
        }
        old != (hints.dialog, hints.fixed, hints.no_resize)
    }

    pub(super) fn prefers_float(&self) -> bool {
        self.hints.dialog || self.hints.modal || self.parent.is_some() || self.fixed_size()
    }

    /// The client request precedes any WM-imposed tile. Subtract frame
    /// extents in X units, the inverse of configure_managed.
    pub fn preferred_size(&self, scale: Scale) -> Option<(i32, i32)> {
        if self.override_redirect || !self.prefers_float() {
            return None;
        }
        let (w, h) = self
            .hints
            .fixed
            .unwrap_or((self.requested.w, self.requested.h));
        let [left, right, top, bottom] = self.extents().unwrap_or_default();
        (w > left + right && h > top + bottom)
            .then(|| scale.size_to_physical((w - left - right, h - top - bottom)))
    }

    pub fn fixed_size(&self) -> bool {
        self.hints.fixed.is_some() || self.hints.no_resize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_x11::Property;
    use wm_core_api::layout::Rect;

    fn atoms() -> Atoms {
        Atoms::from_ids(&(1..=Atoms::NAMES.len() as u32).collect::<Vec<_>>()).unwrap()
    }

    fn set(window: &mut Window, atoms: &Atoms, atom: u32, kind: u32, words: &[u32]) {
        let data = words
            .iter()
            .flat_map(|x| x.to_le_bytes())
            .collect::<Vec<_>>();
        let property = Property {
            kind,
            format: 32,
            remaining: 0,
            data: &data,
        };
        window.update_sizing(atoms, atom, atoms.metadata(atom, &property));
    }

    #[test]
    fn exact_size_needs_both_flags_and_valid_dimensions() {
        let a = atoms();
        let mut w = Window::default();
        let mut hints = [0; 18];
        hints[5..9].copy_from_slice(&[413, 378, 413, 378]);
        for flags in [0, P_MIN_SIZE, P_MAX_SIZE] {
            hints[0] = flags;
            set(&mut w, &a, a.normal_hints, a.size_hints, &hints);
            assert!(!w.prefers_float());
        }
        hints[0] = P_MIN_SIZE | P_MAX_SIZE;
        set(&mut w, &a, a.normal_hints, a.size_hints, &hints);
        assert_eq!(w.preferred_size(Scale::ONE), Some((413, 378)));
        w.gtk_extents = Some([2, 1, 4, 2]);
        assert_eq!(w.preferred_size(Scale::from_120(150)), Some((513, 465)));
        hints[7] += 1;
        set(&mut w, &a, a.normal_hints, a.size_hints, &hints);
        assert!(!w.prefers_float());
        for width in [0, 65536, u32::MAX] {
            hints[5] = width;
            hints[7] = width;
            set(&mut w, &a, a.normal_hints, a.size_hints, &hints);
            assert!(!w.prefers_float());
        }
    }

    #[test]
    fn proton_normal_window_updates_size_without_changing_class_or_type() {
        // Observed on the language selector. The game can share this class
        // and focus model, so neither of them implies floating.
        let a = atoms();
        let mut w = Window {
            requested: Rect::new(0, 0, 409, 348),
            class: b"steam_proton".to_vec(),
            accepts_focus: Some(false),
            ..Window::default()
        };
        set(&mut w, &a, a.window_type, 4, &[a.normal]);
        assert_eq!(w.preferred_size(Scale::ONE), None);
        set(&mut w, &a, a.motif, a.motif, &[3, 0x24, 0, 0, 0]);
        assert_eq!(w.preferred_size(Scale::ONE), Some((409, 348)));
        let mut hints = [0; 18];
        hints[0] = P_MIN_SIZE | P_MAX_SIZE | (1 << 9);
        hints[5..9].copy_from_slice(&[415, 380, 415, 380]);
        hints[17] = 10; // StaticGravity
        set(&mut w, &a, a.normal_hints, a.size_hints, &hints);
        assert_eq!(w.preferred_size(Scale::ONE), Some((415, 380)));
        w.update_sizing(&a, a.motif, None);
        assert_eq!(w.preferred_size(Scale::ONE), Some((415, 380)));
        w.update_sizing(&a, a.normal_hints, None);
        assert_eq!(w.preferred_size(Scale::ONE), None);
    }

    #[test]
    fn motif_resize_exclusions_are_not_decorations() {
        let a = atoms();
        let mut w = Window::default();
        for (flags, funcs, fixed) in [
            (2, 0, false),
            (1, 1, false),
            (1, 2, false),
            (1, 3, true),
            (1, 36, true),
        ] {
            set(&mut w, &a, a.motif, a.motif, &[flags, funcs, 0, 0, 0]);
            assert_eq!(w.fixed_size(), fixed);
        }
        assert!(w.update_sizing(&a, a.motif, None));
        assert!(!w.prefers_float());
    }

    #[test]
    fn ewmh_type_order_deletion_and_overrides() {
        let a = atoms();
        let mut w = Window {
            requested: Rect::new(0, 0, 240, 160),
            ..Window::default()
        };
        set(&mut w, &a, a.window_type, 4, &[a.normal, a.dialog]);
        assert!(!w.prefers_float());
        for role in [a.splash, a.popup_menu, a.utility, a.dialog, a.toolbar] {
            set(&mut w, &a, a.window_type, 4, &[role, a.normal]);
            assert_eq!(w.preferred_size(Scale::ONE), Some((240, 160)));
        }
        w.override_redirect = true;
        assert_eq!(w.preferred_size(Scale::ONE), None);
        assert!(w.update_sizing(&a, a.window_type, None));
        assert!(!w.prefers_float());
    }
}
