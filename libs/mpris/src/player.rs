use std::collections::BTreeMap;
use std::time::Instant;
use stilra_dbus::Value;

const MICROS_PER_SECOND: f64 = 1_000_000.0;

const STATUS_PLAYING: &str = "Playing";
const STATUS_PAUSED: &str = "Paused";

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

        if let Some(Value::String(status)) = props.get("PlaybackStatus") {
            self.playback = parse_playback(status);
        }

        if let Some(Value::Double(rate)) = props.get("Rate")
            && rate.is_finite()
        {
            self.rate = *rate;
        }

        if let Some(metadata) = props.get("Metadata").and_then(|v| v.as_dict_sv().ok()) {
            self.update_metadata(&metadata, artwork_filter);
        }

        if let Some(Value::I64(position_us)) = props.get("Position") {
            self.seek(*position_us);
        }
    }

    fn update_metadata(
        &mut self,
        metadata: &BTreeMap<&str, &Value>,
        artwork_filter: Option<fn(&str) -> bool>,
    ) {
        self.title = string_value(metadata.get("xesam:title")).unwrap_or_default();
        self.artists = match metadata.get("xesam:artist") {
            Some(Value::Array(_, values)) => values
                .iter()
                .filter_map(|value| string_value(Some(&value)))
                .collect(),
            _ => vec![],
        };
        self.art_url = string_value(metadata.get("mpris:artUrl"))
            .filter(|url| artwork_filter.is_none_or(|filter| filter(url)));
        self.length_us = match metadata.get("mpris:length") {
            Some(Value::I64(length)) if *length >= 0 => Some(*length),
            _ => None,
        };

        let track = match metadata.get("mpris:trackid") {
            Some(Value::Path(path)) => Some(path.clone()),
            _ => None,
        };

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

fn string_value(value: Option<&&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}
