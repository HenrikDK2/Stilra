//! What must be drawn again, on every lock output or on the one with the content.

use super::{LockViews, Screen};
use crate::wl::OutputId;

impl<D, V> LockViews<D, V> {
    /// Repaint every output, for a change of the backdrop.
    pub fn invalidate(&mut self) {
        for screen in self.screens.values_mut() {
            screen.invalidate();
        }
    }

    /// Whether a configured output can paint its pending damage.
    pub fn needs_paint(&self, paced: bool) -> bool {
        self.screens
            .values()
            .any(|screen| screen.needs_paint(paced))
    }

    /// Repaint the output with the content.
    pub fn invalidate_content(&mut self) {
        if let Some(screen) = self.content.and_then(|id| self.screens.get_mut(&id)) {
            screen.invalidate();
        }
    }

    /// Damage a logical rectangle of the content.
    #[cfg(feature = "ui")]
    pub fn invalidate_rect(&mut self, rect: stilra_ui::Rect) {
        if let Some(screen) = self.content.and_then(|id| self.screens.get_mut(&id)) {
            screen.invalidate_rect(rect);
        }
    }

    /// Damage the logical rectangle `region` gives for the size of the content's output.
    #[cfg(feature = "ui")]
    pub fn invalidate_region(&mut self, region: impl FnOnce(crate::Size) -> stilra_ui::Rect) {
        if let Some(size) = self.content.and_then(|id| self.size(id)) {
            self.invalidate_rect(region(size));
        }
    }

    /// Change the retained view state of one output and repaint it.
    pub fn refresh(&mut self, id: OutputId, change: impl FnOnce(&mut V)) {
        if let Some(screen) = self.screens.get_mut(&id) {
            change(&mut screen.model);
            screen.invalidate();
        }
    }
}

impl<V> Screen<V> {
    pub(super) fn needs_paint(&self, paced: bool) -> bool {
        self.dirty && !self.size.is_empty() && (!paced || self.target.ready())
    }

    #[cfg(feature = "ui")]
    fn invalidate_rect(&mut self, rect: stilra_ui::Rect) {
        if !self.dirty {
            self.damage = Some(rect);
        } else if let Some(damage) = &mut self.damage {
            *damage = damage.union(rect);
        }

        self.dirty = true;
    }

    pub(super) fn invalidate(&mut self) {
        self.dirty = true;

        #[cfg(feature = "ui")]
        {
            self.damage = None;
        }
    }
}
