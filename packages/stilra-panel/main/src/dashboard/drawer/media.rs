use super::{Command, SliderKey, View, Zone, tiles::MEDIA};
use crate::popup::Control;
use panel_media::{Playback, Player, TrackId, Transport};
use std::time::{Duration, Instant};
use stilra_ui::{Rect, widgets::TransportLayout};

pub const BUTTONS: [Transport; 3] = [Transport::Previous, Transport::PlayPause, Transport::Next];
const SECOND: i64 = 1_000_000;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Media {
    pub buttons: [bool; 3],
    pub length: Option<i64>,
    pub target: Option<TrackId>,
    track: Option<TrackId>,
}

impl Media {
    pub fn from_player(player: &Player) -> Self {
        Self {
            buttons: player.transport_buttons(),
            length: player
                .length_us
                .filter(|_| player.playback != Playback::Stopped),
            target: player.seek_target(),
            track: Some(player.track_id()),
        }
    }

    pub fn height(self) -> i32 {
        if self.length.is_some() { 88 } else { 60 }
    }

    pub fn layout(self, area: Rect) -> TransportLayout {
        TransportLayout::new(area, self.buttons, self.length.is_some())
    }

    pub fn zone(self, area: Rect, x: i32, y: i32) -> Zone {
        let layout = self.layout(area);
        if layout.title.contains(x, y) {
            return Zone::MediaName;
        }
        if let Some(track) = layout.track
            && track.inset(-10).contains(x, y)
        {
            return if self.target.is_some() {
                Zone::Seek(position(track, x, self.length.unwrap_or_default()))
            } else {
                Zone::Progress
            };
        }
        layout
            .buttons(stilra_raster::IconKind::Play, 0)
            .find_map(|(i, button)| {
                button
                    .bounds()
                    .contains(x, y)
                    .then_some(Zone::Transport(BUTTONS[i]))
            })
            .unwrap_or(Zone::Body)
    }

    fn stops(self) -> impl DoubleEndedIterator<Item = MediaFocus> {
        std::iter::once(MediaFocus::Title)
            .chain(
                self.buttons
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, enabled)| enabled.then_some(MediaFocus::Button(i))),
            )
            .chain(self.target.map(|_| MediaFocus::Timeline))
    }
}

fn position(track: Rect, x: i32, length: i64) -> i64 {
    if length <= 0 {
        return 0;
    }
    let width = i64::from(track.width.max(1));
    let offset = (i64::from(x) - i64::from(track.x)).clamp(0, width);
    let scaled = i128::from(offset) * i128::from(length) / i128::from(width);
    i64::try_from(scaled)
        .unwrap_or(length)
        .min(length.saturating_sub(1))
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum MediaFocus {
    #[default]
    Title,
    Button(usize),
    Timeline,
}

#[derive(Clone, Copy, Default)]
pub struct MediaState {
    pub focus: MediaFocus,
    pub drag: Option<i64>,
    pub position: i64,
    // set_tiles resets this state whenever the track or playback target changes.
    pending: Option<(Instant, i64)>,
    // A Seeked signal can acknowledge an earlier step in the same burst.
    earlier: [i64; 8],
    queued: usize,
}

impl MediaState {
    fn submit(&mut self, now: Instant, at: i64) {
        if let Some((sent, previous)) = self.pending
            && now.saturating_duration_since(sent) < Duration::from_secs(2)
        {
            self.earlier.rotate_right(1);
            self.earlier[0] = previous;
            self.queued = (self.queued + 1).min(self.earlier.len());
        } else {
            self.queued = 0;
        }
        self.pending = Some((now, at));
    }

    fn observe(&mut self, position: i64, (sampled, value): (Instant, i64)) -> i64 {
        if let Some((sent, requested)) = self.pending
            && sampled > sent
            && (value == requested || !self.earlier[..self.queued].contains(&value))
        {
            self.pending = None;
        }
        std::mem::replace(&mut self.position, position)
    }

    fn seek(&mut self, key: SliderKey, length: i64, now: Instant) -> i64 {
        let base = self
            .pending
            .filter(|(sent, _)| now.saturating_duration_since(*sent) < Duration::from_secs(2))
            .map_or(self.position, |(_, at)| at);
        let at = match key {
            SliderKey::Minimum => 0,
            SliderKey::Maximum => length - 1,
            SliderKey::Step(seconds) => base.saturating_add(i64::from(seconds) * SECOND),
        }
        .clamp(0, length - 1);
        self.submit(now, at);
        at
    }
}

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
            self.playback.submit(Instant::now(), at);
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

    /// Tab follows the actual buttons in visual order and finishes on a seekable track.
    pub fn step_media(&mut self, forward: bool) -> bool {
        if self.drawer_focus.current() != Some(MEDIA) {
            return false;
        }
        let current = self.playback.focus;
        let mut stops = self.tiles.media.stops();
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
        if self.drawer_focus.current() != Some(MEDIA) || self.playback.focus != MediaFocus::Timeline
        {
            return false;
        }
        let media = self.tiles.media;
        let (Some(target), Some(length)) = (media.target, media.length) else {
            return false;
        };
        let at = self.playback.seek(key, length, Instant::now());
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
        services: &crate::services::Services,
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
mod tests {
    use super::*;

    #[test]
    fn repeated_seeks_use_the_pending_target_until_feedback_or_timeout() {
        let mut state = MediaState {
            position: 20 * SECOND,
            ..MediaState::default()
        };
        let now = Instant::now();
        let step = SliderKey::Step(5);
        assert_eq!(state.seek(step, 60 * SECOND, now), 25 * SECOND);
        state.observe(20 * SECOND, (now, 20 * SECOND));
        assert_eq!(state.seek(step, 60 * SECOND, now), 30 * SECOND);
        state.observe(25 * SECOND, (now + Duration::from_micros(1), 25 * SECOND));
        assert_eq!(
            state.seek(step, 60 * SECOND, now + Duration::from_micros(2)),
            35 * SECOND
        );
        state.observe(28 * SECOND, (now + Duration::from_millis(1), 28 * SECOND));
        assert_eq!(
            state.seek(step, 60 * SECOND, now + Duration::from_millis(2)),
            33 * SECOND
        );
        assert_eq!(
            state.seek(step, 60 * SECOND, now + Duration::from_secs(5)),
            33 * SECOND
        );
        state.position = i64::MAX;
        state.pending = None;
        assert_eq!(state.seek(step, i64::MAX, now), i64::MAX - 1);
    }

    #[test]
    fn endpoints_and_invalid_rates_cannot_spin_the_panel() {
        for rate in [0., f64::NAN] {
            assert_eq!(next_tick(SECOND, 2 * SECOND, rate), None);
        }
        assert_eq!(next_tick(2 * SECOND, 2 * SECOND, 1.), None);
        assert_eq!(next_tick(0, 2 * SECOND, -1.), None);
        assert_eq!(next_tick(SECOND / 2, 2 * SECOND, 2.), Some(250_000_000));
        assert_eq!(
            next_tick(SECOND / 2, 2 * SECOND, f64::MAX),
            Some(50_000_000)
        );
    }

    #[test]
    fn seek_position_handles_extreme_lengths_without_overflow() {
        let track = Rect::new(10, 0, 200, 4);
        assert_eq!(position(track, 110, i64::MAX), i64::MAX / 2);
        assert_eq!(position(track, 210, i64::MAX), i64::MAX - 1);
        assert_eq!(position(track, 110, 0), 0);
        assert_eq!(position(track, 110, -5), 0);
    }
}
