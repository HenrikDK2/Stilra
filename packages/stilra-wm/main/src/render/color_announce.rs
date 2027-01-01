//! What each output shows, announced to color management clients.
use crate::handlers::output::globals::OutputGlobalsState as _;
use crate::state::State;
use stilra_color::ColorDescription;
use wayland_server::Resource;

pub(crate) trait ColorState {
    fn set_output_color(&mut self, description: ColorDescription);

    fn announce_output_color(&mut self);

    /// What the output `id` shows and the identity clients know it by.
    fn output_identity(&mut self, id: Option<u32>) -> (ColorDescription, u32);
}

impl ColorState for State {
    fn set_output_color(&mut self, description: ColorDescription) {
        // Each monitor has its own; the views know them.
        if self.views.several() {
            return self.announce_output_color();
        }

        let c = &mut self.displays.color;

        if c.description == description {
            return;
        }

        c.description = description;
        c.identity = c.next_id();
        self.announce_output_color();
    }

    fn announce_output_color(&mut self) {
        self.displays.color.cleanup();

        for output in &self.displays.color.outputs {
            output.image_description_changed();
        }

        for out in &self.displays.wl {
            if out.is_alive() && out.version() >= 2 {
                out.done();
            }
        }

        for index in 0..self.displays.color.feedback.len() {
            let object = &self.displays.color.feedback[index].1;
            let preferred = self
                .surfaces
                .iter()
                .find(|surface| surface.obj == *object)
                .and_then(|surface| surface.output);
            let image = self.output_identity(preferred).1;
            self.displays.color.feedback[index]
                .0
                .preferred_changed(image);
        }
    }

    fn output_identity(&mut self, id: Option<u32>) -> (ColorDescription, u32) {
        let several = self.views.color_of(id, self.render.output_color.as_deref());
        let sdr = several.is_none() && self.sdr_description(id);
        let c = &mut self.displays.color;

        match several {
            Some(color) => (color, c.id_of(color)),
            None if sdr => (ColorDescription::default(), c.sdr_id()),
            None => (c.description, c.current_id()),
        }
    }
}

trait ColorStateLocal {
    fn sdr_description(&self, id: Option<u32>) -> bool;
}

impl ColorStateLocal for State {
    fn sdr_description(&self, id: Option<u32>) -> bool {
        self.hdr.per_output.is_some()
            && self.render.output_color.is_some()
            && id
                .and_then(|id| self.output_by_id(id))
                .is_some_and(|output| !output.hdr)
    }
}
