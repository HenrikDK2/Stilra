//! Color pick overlay of the host: report the covered output, receive the
//! frame, paint the loupe, answer with the clicked pixel.
use super::{
    PickOutcome, host::Host, host_paint::picker_text, keys::Reply, surface::Kind,
    ui::painter::Painter,
};

use stilra_image::Image;

impl Host {
    /// The capture of the output behind color pick `ticket` arrived.
    pub fn show_frame(&mut self, ticket: u64, frame: Image) {
        let color = self
            .active
            .as_mut()
            .filter(|active| active.ticket == ticket)
            .and_then(|active| active.color.as_mut());

        if let Some(color) = color {
            color.set_frame(frame);
            self.paint_all();
        }
    }

    pub(super) fn color_reply(&mut self, reply: Option<Reply>) -> bool {
        match reply {
            Some(Reply::Share) => {
                let outcome = self.color_chosen();

                self.finish(outcome);
                false
            }
            Some(Reply::Cancel) => {
                self.finish(PickOutcome::Cancelled);
                false
            }
            Some(Reply::Redraw) => true,
            _ => false,
        }
    }

    fn color_chosen(&self) -> PickOutcome {
        let picked = self
            .active
            .as_ref()
            .and_then(|active| active.color.as_ref())
            .and_then(|color| color.picked());

        picked.map_or(PickOutcome::Failed, PickOutcome::Color)
    }

    /// Draws the transparent overlay with the loupe, and tells the portal
    /// which output it covers once known.
    pub(super) fn paint_color(&mut self) {
        let look = self.look();
        let text = self.text.get_or_insert_with(|| picker_text(&look));
        let (Some(link), Some(active)) = (&mut self.link, &mut self.active) else {
            return;
        };

        let (Some(color), Some(surface)) = (&active.color, &mut active.color_surface) else {
            return;
        };

        if !surface.mapped() {
            return;
        }

        if surface.busy() {
            surface.stale = true;
            return;
        }

        let (width, height) = surface.size;

        // Transparent: the frame wm captured must not contain the overlay.
        self.pixels.clear();
        self.pixels.resize(surface.pixel_count(), 0);

        let mut painter = Painter::new(
            &mut self.pixels,
            ((width, height), surface.scale()),
            &mut self.shapes,
            text,
            &look.theme,
        );

        color.paint(&mut painter);

        if let Some(shm) = &link.state.globals.shm {
            surface.present(&self.pixels, shm, &link.queue.handle());
            let _ = link.connection.flush();
        }

        if !active.color_reported
            && let Some(output) = link.state.output_of(Kind::Color)
        {
            active.color_reported = true;
            self.views.push((active.ticket, output.to_owned()));
        }
    }
}
