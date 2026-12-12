use super::{Playback, Player, PlayerFields};
use crate::{PLAYER, Transport};
use std::sync::atomic::{AtomicU64, Ordering};
use stilra_dbus::{Message, Value};

/// Opaque identity for a track on one player owner, even across reused MPRIS paths.
///
/// ```text
/// let command = player.seek_target().map(|track| Transport::SetPosition(track, 0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackId(u64);

impl TrackId {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Default, Debug)]
pub(super) struct Capabilities {
    control: bool,
    seek: bool,
    skip: [bool; 2],
    toggle: [bool; 2],
}

impl Capabilities {
    pub(super) fn update(&mut self, fields: &PlayerFields<'_>) {
        self.control = fields.control.unwrap_or(self.control);
        self.seek = fields.seek.unwrap_or(self.seek);
        self.skip[0] = fields.previous.unwrap_or(self.skip[0]);
        self.skip[1] = fields.next.unwrap_or(self.skip[1]);
        self.toggle[0] = fields.play.unwrap_or(self.toggle[0]);
        self.toggle[1] = fields.pause.unwrap_or(self.toggle[1]);
    }
}

impl Player {
    /// Identity of the currently displayed track on this owner.
    pub fn track_id(&self) -> TrackId {
        self.track_id
    }

    /// Previous, play/pause and next, each independent of the other actions.
    pub fn transport_buttons(&self) -> [bool; 3] {
        let caps = &self.capabilities;
        let [previous, next] = caps.skip;
        let [play, pause] = caps.toggle;
        let toggle = if self.playback == Playback::Playing {
            pause
        } else {
            play
        };
        [previous, toggle, next].map(|enabled| enabled && caps.control)
    }

    /// SetPosition requires both a valid current track path and an advertised seek range.
    pub fn seek_target(&self) -> Option<TrackId> {
        let track = self.track.as_deref()?;
        (self.capabilities.control
            && self.capabilities.seek
            && self.length_us.is_some()
            && self.playback != Playback::Stopped
            && track.starts_with('/')
            && track != "/org/mpris/MediaPlayer2/TrackList/NoTrack")
            .then_some(self.track_id)
    }

    /// A property refresh during a drag need not cancel the seek. Match the
    /// same path and full title identity as incremental metadata updates.
    pub(crate) fn retain_seek_target(&mut self, previous: &Self) {
        if previous.ready
            && self.owner == previous.owner
            && self.track == previous.track
            && self.title == previous.title
            && self.oversized_title == previous.oversized_title
            && self.seek_target().is_some()
            && let Some(target) = previous.seek_target()
        {
            self.track_id = target;
        }
    }

    pub(crate) fn command(&self, command: Transport) -> Option<Message> {
        let [previous, toggle, next] = self.transport_buttons();
        let (member, body) = match command {
            Transport::Previous if previous => ("Previous", vec![]),
            // Some streams only implement Pause or Play, without a usable toggle.
            Transport::PlayPause if toggle => {
                let member = match self.capabilities.toggle {
                    [false, true] => "Pause",
                    [true, false] => "Play",
                    _ => "PlayPause",
                };
                (member, vec![])
            }
            Transport::Next if next => ("Next", vec![]),
            Transport::SetPosition(track, position) if self.seek_target() == Some(track) => {
                let position = position.clamp(0, self.length_us? - 1);
                (
                    "SetPosition",
                    vec![Value::Path(self.track.clone()?), Value::I64(position)],
                )
            }
            _ => return None,
        };

        Some(PLAYER.call(&self.owner, member, body))
    }
}
