use super::Zone;
use panel_media::{Playback, Transport};
const SECOND: i64 = 1_000_000;
use super::{Command, MediaFocus, SliderKey, View};
use crate::dashboard::popup::Control;
use panel_dashboard::drawer::{media::position, tiles::MEDIA};
use stilra_wlclient::monotonic_ns;
impl crate::Screen {
    pub fn drag_media(&mut self, x: i32) -> bool {
        let Some(last) = self.playback.drag else {
            return false;
        };
        let area = self.drawer_layout().controls[MEDIA];
        let media = self.tiles.media;
        if let (Some(track), Some(length)) = (media.layout(area).track, media.length) {
            let at = position(track, x, length);
            if at != last {
                self.playback.drag = Some(at);
                self.damage_media();
            }
        }
        true
    }

    pub fn release_media(&mut self, x: i32, y: i32) -> bool {
        if self.playback.drag.take().is_none() {
            return false;
        }

        self.damage_media();
        if let Some(target) = self.tiles.media.target
            && let Some(super::Hit {
                zone: Zone::Seek(at),
                ..
            }) = self.drawer_hit(x, y)
        {
            self.playback.submit(monotonic_ns(), at);
            self.commands
                .push(Command::Transport(Transport::SetPosition(target, at)));
        }
        true
    }

    pub fn damage_media(&mut self) {
        if let Some(rail) = &self.rail {
            self.dirty[rail.widgets.len() + 4 + MEDIA] = true;
        }
    }

    pub(crate) fn reconcile_media_focus(&mut self) {
        if self.drawer.is_some()
            && self.playback.focus == MediaFocus::Timeline
            && self
                .tiles
                .media
                .layout(self.drawer_layout().controls[MEDIA])
                .track
                .is_none()
        {
            self.playback.focus = MediaFocus::Title;
            self.damage_media();
        }
    }

    /// Tab follows the actual buttons in visual order and finishes on a seekable track.
    pub fn step_media(&mut self, forward: bool) -> bool {
        if self.drawer_input.focus.current() != Some(MEDIA) {
            return false;
        }

        self.reconcile_media_focus();
        let current = self.playback.focus;
        let area = self.drawer_layout().controls[MEDIA];
        let visible = self.tiles.media.layout(area).track.is_some();
        let mut stops = self
            .tiles
            .media
            .stops()
            .filter(|stop| visible || *stop != MediaFocus::Timeline);
        let next = if forward {
            stops.find(|stop| *stop == current);
            stops.next()
        } else {
            stops.rfind(|stop| *stop == current);
            stops.next_back()
        };

        self.playback.focus = next.unwrap_or_default();
        self.dirty[0] = true;
        next.is_some()
    }

    pub fn media_key(&mut self, key: SliderKey) -> bool {
        if self.drawer_input.focus.current() != Some(MEDIA)
            || self.playback.focus != MediaFocus::Timeline
        {
            return false;
        }
        let media = self.tiles.media;
        self.reconcile_media_focus();
        if self.playback.focus != MediaFocus::Timeline {
            return false;
        }
        let (Some(target), Some(length)) = (media.target, media.length) else {
            return false;
        };
        let at = self.playback.seek(key, length, monotonic_ns());
        self.commands
            .push(Command::Transport(Transport::SetPosition(target, at)));
        true
    }
}

impl crate::State {
    /// Position is extrapolated from MPRIS events. Sleep through hidden / paused playback
    /// and damage only the visible tile when the displayed second changes.
    pub fn media_deadline(
        &mut self,
        services: &crate::status::services::Services,
        now: u64,
    ) -> Option<u64> {
        let mut deadline = None;
        for (_, screen) in self.screens.iter_mut() {
            if screen.section_closing
                || !matches!(
                    screen.drawer,
                    Some(View::Dashboard | View::Section(Control::Media))
                )
                || screen.playback.drag.is_some()
                || screen.tiles.media.length.is_none()
                || screen.rail.is_none()
                || screen.drawer_layout().controls[MEDIA].height < 64
            {
                continue;
            }

            let player = services.media.players().active()?;
            let at = player.current_position_us();
            let last = screen.playback.observe(at, player.position_sample());
            if last / SECOND != at / SECOND
                || (last != at
                    && (player.playback != Playback::Playing || Some(at) == player.length_us))
            {
                screen.damage_media();
            }
            if player.playback == Playback::Playing
                && let Some(delay) = next_tick(at, player.length_us?, player.rate)
            {
                deadline = Some(now.saturating_add(delay));
            }
        }

        deadline
    }
}

fn next_tick(at: i64, length: i64, rate: f64) -> Option<u64> {
    let distance = if rate > 0. && at < length {
        (SECOND - at % SECOND).min(length - at)
    } else if rate < 0. && at > 0 {
        at % SECOND + 1
    } else {
        return None;
    };
    Some(((distance as f64 * 1000. / rate.abs()) as u64).clamp(50_000_000, 60_000_000_000))
}

#[cfg(test)]
mod tests;
