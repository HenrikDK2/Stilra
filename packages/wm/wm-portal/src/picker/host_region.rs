//! Region overlay lifecycle: open over the picker's output, close back.
use super::{
    PickOutcome,
    host::Host,
    surface::{Kind, Surface},
};

impl Host {
    /// Hides the picker and covers its output with the region overlay.
    pub(super) fn open_region(&mut self, only: bool) {
        let (Some(link), Some(active)) = (&mut self.link, &mut self.active) else {
            return;
        };

        let globals = &link.state.globals;
        let (Some(compositor), Some(shell)) = (&globals.compositor, &globals.shell) else {
            return;
        };

        let name = link.state.output_of(Kind::Picker).map(str::to_owned);
        let proxy = name
            .as_deref()
            .and_then(|name| globals.outputs.iter().find(|known| known.name == name))
            .map(|known| known.proxy.clone());
        let queue = link.queue.handle();

        active.region_surface = Some(Surface::new(
            Kind::Region,
            compositor,
            shell,
            proxy.as_ref(),
            &globals.scaling,
            &queue,
        ));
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

        let globals = &link.state.globals;

        if let (Some(compositor), Some(shell)) = (&globals.compositor, &globals.shell) {
            let queue = link.queue.handle();

            active.surface = Some(Surface::new(
                Kind::Picker,
                compositor,
                shell,
                None,
                &globals.scaling,
                &queue,
            ));
            let _ = link.connection.flush();
        }
    }
}
