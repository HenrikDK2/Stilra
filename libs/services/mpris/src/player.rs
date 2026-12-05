use std::collections::BTreeMap;
use std::time::Instant;
use stilra_dbus::Value;

const MICROS_PER_SECOND: f64 = 1_000_000.0;

const STATUS_PLAYING: &str = "Playing";
const STATUS_PAUSED: &str = "Paused";

stilra_dbus::proxy_properties! {
    struct PlayerFields<'a> {
        status: &'a str = "PlaybackStatus" => String,
        metadata: &'a Value = "Metadata" => Value,
        rate: f64 = "Rate" => Double,
        position: i64 = "Position" => I64,
    }
}

stilra_dbus::proxy_properties! {
    struct TrackFields<'a> {
        title: &'a str = "xesam:title" => String,
        artists: &'a [Value] = "xesam:artist" => Array,
        art_url: &'a str = "mpris:artUrl" => String,
        length: i64 = "mpris:length" => I64,
        track: &'a str = "mpris:trackid" => Path,
    }
}

/// MPRIS `PlaybackStatus`; unknown values count as stopped.
///
/// ```
/// use stilra_mpris::Playback;
///
/// assert_eq!(Playback::default(), Playback::Stopped);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Playback {
    Playing,
    Paused,
    #[default]
    Stopped,
}

/// One MPRIS player. Position is anchored to the last property or seek event.
///
/// ```
/// use std::time::Instant;
/// use stilra_mpris::Player;
///
/// fn track_label(player: &Player) -> String {
///     format!("{} · {} s", player.title, player.position_us(Instant::now()) / 1_000_000)
/// }
/// ```
#[derive(Debug)]
pub struct Player {
    /// Well-known bus name, `org.mpris.MediaPlayer2.*`.
    pub name: String,
    pub title: String,
    pub artists: Vec<String>,
    pub art_url: Option<String>,
    pub length_us: Option<i64>,
    pub playback: Playback,
    pub rate: f64,
    /// Unique bus name that currently owns `name`; signals match on it.
    pub(crate) owner: String,
    /// False until the first full property snapshot arrives.
    pub(crate) ready: bool,
    /// Position in microseconds at `anchor`.
    position: i64,
    anchor: Instant,
    /// Track id; a change resets the position.
    track: Option<String>,
}

impl Player {
    pub(crate) fn new(name: String, owner: String) -> Self {
        Self {
            name,
            owner,
            title: String::new(),
            artists: vec![],
            art_url: None,
            length_us: None,
            playback: Playback::Stopped,
            rate: 1.0,
            position: 0,
            anchor: Instant::now(),
            track: None,
            ready: false,
        }
    }

    /// Current position in microseconds, advanced by playback rate while playing.
    pub fn position_us(&self, now: Instant) -> i64 {
        let elapsed_us = if self.playback == Playback::Playing {
            let elapsed_seconds = now.saturating_duration_since(self.anchor).as_secs_f64();
            elapsed_seconds * MICROS_PER_SECOND * self.rate
        } else {
            0.0
        };

        self.position
            .saturating_add(elapsed_us as i64)
            .clamp(0, self.length_us.unwrap_or(i64::MAX))
    }

    pub(crate) fn seek(&mut self, position_us: i64) {
        self.position = position_us;
        self.anchor = Instant::now();
    }

    pub(crate) fn update(&mut self, props: &Value, artwork_filter: Option<fn(&str) -> bool>) {
        let Ok(props) = props.as_dict_sv() else {
            return;
        };

        // Settle the position under the old rate and status before they change.
        self.seek(self.position_us(Instant::now()));
        let fields = PlayerFields::read_fields(|key| props.get(key).copied());

        if let Some(status) = fields.status {
            self.playback = parse_playback(status);
        }

        if let Some(rate) = fields.rate.filter(|rate| rate.is_finite()) {
            self.rate = rate;
        }

        if let Some(metadata) = fields.metadata.and_then(|value| value.as_dict_sv().ok()) {
            self.update_metadata(&metadata, artwork_filter);
        }

        if let Some(position_us) = fields.position {
            self.seek(position_us);
        }
    }

    fn update_metadata(
        &mut self,
        metadata: &BTreeMap<&str, &Value>,
        artwork_filter: Option<fn(&str) -> bool>,
    ) {
        let fields = TrackFields::read_fields(|key| metadata.get(key).copied());
        self.title = fields.title.unwrap_or_default().into();
        self.artists = fields
            .artists
            .unwrap_or_default()
            .iter()
            .filter_map(|value| match value {
                Value::String(name) => Some(name.clone()),
                _ => None,
            })
            .collect();
        self.art_url = fields
            .art_url
            .filter(|url| artwork_filter.is_none_or(|filter| filter(url)))
            .map(str::to_owned);
        self.length_us = fields.length.filter(|length| *length >= 0);
        let track = fields.track.map(str::to_owned);

        if track != self.track {
            self.seek(0);
            self.track = track;
        }
    }
}

fn parse_playback(status: &str) -> Playback {
    match status {
        STATUS_PLAYING => Playback::Playing,
        STATUS_PAUSED => Playback::Paused,
        _ => Playback::Stopped,
    }
}
