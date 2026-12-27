use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use stilra_app::ui::interact::Ease;

/// Eased selection per sidebar row path.
pub(super) struct Selection {
    eases: BTreeMap<PathBuf, (Ease, u64)>,
    generation: u64,
    /// Time the eases are painted at; `u64::MAX` settles them (animations off).
    sample: u64,
    moving: bool,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            eases: BTreeMap::new(),
            generation: 0,
            sample: u64::MAX,
            moving: false,
        }
    }
}

impl Selection {
    /// Retarget every row to `current`; true while any row still needs a frame.
    pub fn advance<'a>(
        &mut self,
        paths: impl Iterator<Item = &'a Path>,
        current: &Path,
        now: u64,
        animate: bool,
    ) -> bool {
        self.sample = if animate { now } else { u64::MAX };
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;

        for path in paths {
            let on = path == current;
            if let Some((ease, seen)) = self.eases.get_mut(path) {
                ease.set(on, now);
                *seen = generation;
            } else {
                let mut ease = Ease::resting(on);
                ease.set(on, now);
                self.eases.insert(path.to_path_buf(), (ease, generation));
            }
        }

        self.eases.retain(|_, (_, seen)| *seen == generation);

        let moving = animate && self.eases.values().any(|(ease, _)| ease.moving(now));
        std::mem::replace(&mut self.moving, moving) || moving
    }

    /// Eased selection of the row for `path`: 0 (off) to 1 (selected).
    pub fn amount(&self, path: &Path, current: &Path) -> f32 {
        self.eases.get(path).map_or_else(
            || f32::from(u8::from(path == current)),
            |(ease, _)| ease.amount(self.sample),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Selection;
    use std::path::Path;

    #[test]
    fn prunes_removed_paths_while_keeping_active_eases() {
        let mut selection = Selection::default();
        let a = Path::new("/home");
        let b = Path::new("/tmp");
        selection.advance([a, b].into_iter(), a, 1_000, true);
        assert_eq!(selection.eases.len(), 2);

        selection.advance([a].into_iter(), a, 2_000, true);
        assert_eq!(selection.eases.len(), 1);
        assert!(selection.eases.contains_key(a));
        assert!(!selection.eases.contains_key(b));
    }
}

#[test]
fn delayed_final_frame_damages_once() {
    let mut selection = Selection::default();
    let path = Path::new("/a");
    let other = Path::new("/b");
    selection.advance([path].into_iter(), other, 1, true);
    assert!(selection.advance([path].into_iter(), path, 2, true));
    assert!(selection.advance([path].into_iter(), path, 5_000_000_000, true));
    assert_eq!(selection.amount(path, path), 1.0);
    assert!(!selection.advance([path].into_iter(), path, 5_000_000_001, true));
}
