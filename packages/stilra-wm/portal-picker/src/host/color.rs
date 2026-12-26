//! Color pick overlay of the host: report the covered output, receive the
//! frame, paint the loupe, answer with the clicked pixel.
use crate::{PickOutcome, color_ui::ColorUi, host::Host, keys::Reply};

use stilra_image_api::Image;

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
            self.paint_all(true);
        }
    }

    pub(super) fn color_input(&mut self, input: impl FnOnce(&mut ColorUi) -> Reply) -> bool {
        let reply = self
            .active
            .as_mut()
            .and_then(|active| active.color.as_mut())
            .map(input);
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
}
