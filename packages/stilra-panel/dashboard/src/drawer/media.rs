use super::{SliderKey, Zone};
use panel_media::{Playback, Player, TrackId, Transport};
use stilra_ui::{Rect, widgets::TransportLayout};

pub const BUTTONS: [Transport; 3] = [Transport::Previous, Transport::PlayPause, Transport::Next];
const SECOND: i64 = 1_000_000;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Media {
    pub buttons: [bool; 3],
    pub length: Option<i64>,
    pub target: Option<TrackId>,
    pub track: Option<TrackId>,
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

    pub fn stops(self) -> impl DoubleEndedIterator<Item = MediaFocus> {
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

pub fn position(track: Rect, x: i32, length: i64) -> i64 {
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

#[derive(Clone, Copy)]
struct PendingSeek {
    sent_ns: u64,
    stamp: u64,
    target: i64,
}

#[derive(Clone, Copy, Default)]
pub struct MediaState {
    pub focus: MediaFocus,
    pub drag: Option<i64>,
    pub position: i64,
    // set_tiles resets this state whenever the track or playback target changes.
    pending: Option<PendingSeek>,
    // A Seeked signal can acknowledge an earlier step in the same burst.
    earlier: [i64; 8],
    queued: usize,
}

impl MediaState {
    #[inline]
    pub fn clear_pending(&mut self) {
        self.pending = None;
    }

    #[inline]
    pub fn queued_len(&self) -> usize {
        self.queued
    }

    pub fn pending_at(&self, now_ns: u64) -> Option<i64> {
        self.pending
            .filter(|seek| now_ns.saturating_sub(seek.sent_ns) < 2_000_000_000)
            .map(|seek| seek.target)
    }

    pub fn submit(&mut self, now_ns: u64, at: i64) {
        if let Some(previous) = self.pending_at(now_ns) {
            self.earlier.rotate_right(1);
            self.earlier[0] = previous;
            self.queued = (self.queued + 1).min(self.earlier.len());
        } else {
            self.queued = 0;
        }
        self.pending = Some(PendingSeek {
            sent_ns: now_ns,
            stamp: Player::position_stamp(),
            target: at,
        });
    }

    pub fn observe(&mut self, position: i64, (sampled, value): (u64, i64)) -> i64 {
        if let Some(seek) = self.pending
            && sampled > seek.stamp
            && (value == seek.target || !self.earlier[..self.queued].contains(&value))
        {
            self.pending = None;
        }
        std::mem::replace(&mut self.position, position)
    }

    pub fn seek(&mut self, key: SliderKey, length: i64, now: u64) -> i64 {
        let base = self.pending_at(now).unwrap_or(self.position);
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
