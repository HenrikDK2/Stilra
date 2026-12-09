use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use stilra_app::ui::interact::Ease;

/// Eased selection per sidebar row path.
pub(super) struct Selection {
    eases: BTreeMap<PathBuf, Ease>,
    /// Time the eases are painted at; `u64::MAX` settles them (animations off).
    sample: u64,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            eases: BTreeMap::new(),
            sample: u64::MAX,
        }
    }
}

impl Selection {
    /// Retarget every row to `current`; true while any row still needs a frame.
    pub fn advance(
        &mut self,
        paths: impl Iterator<Item = PathBuf>,
        current: &Path,
        now: u64,
        animate: bool,
    ) -> bool {
        self.sample = if animate { now } else { u64::MAX };

        for path in paths {
            let on = path == current;
            self.eases
                .entry(path)
                .or_insert_with(|| Ease::resting(on))
                .set(on, now);
        }

        animate && self.eases.values().any(|ease| ease.moving(now))
    }

    /// Eased selection of the row for `path`: 0 (off) to 1 (selected).
    pub fn amount(&self, path: &Path, current: &Path) -> f32 {
        self.eases.get(path).map_or_else(
            || f32::from(u8::from(path == current)),
            |ease| ease.amount(self.sample),
        )
    }
}
