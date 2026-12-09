//! Headless color start: the fixture display and its monitor state.

use super::Options;

impl Options {
    pub(crate) fn start_named_color(&self, state: &mut crate::state::State) {
        use crate::render::output_color::{self, Settings};

        let fixture = output_color::fixture_edid();
        let settings = Settings {
            white: self.tuning.reference_white,
            frame_average: fixture.1,
            edid_primaries: fixture.0,
            peak: self.overrides.peak_nits,
            min: self.overrides.min_nits,
            tuning: self.tuning.clone(),
            monitor: Default::default(),
        }
        .with_monitor(output_color::Monitor::fixture(
            state
                .outputs
                .first()
                .map_or("", |output| output.name.as_str()),
        ));

        state.per_output_hdr = Some(self.hdr);
        state.set_named_hdr(&self.named, self.hdr_global, &settings);
        let output = state.outputs.first().map(|output| output.name.clone());

        if let Some(output) = output.filter(|_| state.output_color.is_some()) {
            state.watch_ddc_white(&output, true);
        }

        if state.output_color.is_none() {
            output_color::start_sdr(state, settings);
        }
    }
}
