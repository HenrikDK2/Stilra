//! The dock's themed icons load before the first frame, so tiles never show their initial
//! letter and then switch to the theme.

use super::*;

impl Screen {
    /// Loads the artwork of every dock tile now, for at most the shared first-frame limit.
    pub(super) fn preload_dock_icons(&self, content: &mut Content) {
        let Some(rail) = &self.rail else {
            return;
        };

        let wanted = rail
            .widgets
            .iter()
            .enumerate()
            .filter_map(|(index, widget)| {
                let app = rail.app_at(index)?;
                let side = stilra_ui::widgets::Badge::application_side(widget.rect);

                Some((app.key.as_str(), self.scale.physical(side) as u32))
            });

        content.icons.preload(wanted);
    }
}
