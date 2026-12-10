//! Region overlay lifecycle: open over the picker's output, close back.
use super::{PickOutcome, host::Host, surface::Kind};

impl Host {
    /// Hides the picker and covers its output with the region overlay.
    pub(super) fn open_region(&mut self, only: bool) {
        let (Some(link), Some(active)) = (&mut self.link, &mut self.active) else {
            return;
        };

        let name = link.state.output_of(Kind::Picker).map(str::to_owned);
        let proxy = name
            .as_deref()
            .and_then(|name| {
                link.state
                    .globals
                    .outputs
                    .iter()
                    .find(|known| known.name == name)
            })
            .map(|known| &known.proxy);
        let Some(surface) = link.overlay(Kind::Region, proxy, None) else {
            return;
        };

        active.region_surface = Some(surface);
        active.region_output = name;
        active.region_only = only;
        active.surface = None;
        let _ = link.connection.flush();
    }

    /// Esc in the region overlay: back to the picker, or end a direct request.
    pub(super) fn close_region(&mut self) {
        let Some(active) = &mut self.active else {
            return;
        };

        if active.region_only {
            self.finish(PickOutcome::Cancelled);
            return;
        }

        active.region = None;
        active.region_surface = None;

        let (Some(link), Some(active)) = (&mut self.link, &mut self.active) else {
            return;
        };

        let look = self.look.get_or_insert_with(stilra_config::Look::load);
        active.surface = link.overlay(Kind::Picker, None, Some(look.theme.overlay_scrim));

        if active.surface.is_some() {
            let _ = link.connection.flush();
        }
    }
}
