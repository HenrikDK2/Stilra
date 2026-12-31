use crate::{
    Screen,
    dashboard::popup::{Control, Detail},
};
impl Screen {
    pub fn reveal_history(&mut self) {
        if self.options.control == Some(Control::Notifications) {
            self.options.history.reveal = true;
        }
    }

    pub fn sync_history(&mut self, now: u64, animate: bool) -> bool {
        if self.options.control != Some(Control::Notifications) {
            return false;
        }
        if self.section_closing || self.detail != Some(Detail::Status(Control::Notifications)) {
            self.options.history.stop();
            return false;
        }
        let Some(card) = self.drawer_card() else {
            return false;
        };
        let height = card.list_viewport().height;
        if height <= 0 {
            return false;
        }
        let selected = self.options.selected_slot();
        let history = &mut self.options.history;
        history.animate = animate;
        let before = history.offset;
        let moving = history.advance(height, selected, now);
        let gliding = history
            .presence
            .step(now, animate, crate::dashboard::drawer::CONTENT_WIDTH);
        let gone = history.presence.finished(now, animate);
        let settled = gone.is_some();
        if let Some(ids) = gone {
            self.options
                .settle_departures(&ids, stilra_sys::time::instant());
        }
        let history = &mut self.options.history;
        if std::mem::take(&mut history.changed) || before != history.offset || gliding || settled {
            let pointer = history.pointer;
            self.track_card(pointer);
            self.damage_detail();
        }
        moving || gliding || settled
    }
}

#[cfg(test)]
mod tests;
