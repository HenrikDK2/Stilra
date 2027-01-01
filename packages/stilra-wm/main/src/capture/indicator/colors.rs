//! The indicator's colors follow the output color transform.

use crate::state::State;

pub(crate) trait ShareIndicator {
    /// Re-packs the indicator colors through the current output transform.
    fn refresh_indicator_colors(&mut self);
}

impl ShareIndicator for State {
    fn refresh_indicator_colors(&mut self) {
        let transform = self
            .render
            .output_color
            .as_ref()
            .map(|color| color.frame_transform());

        self.capture
            .indicator
            .configure(&self.style.theme, transform);
    }
}
