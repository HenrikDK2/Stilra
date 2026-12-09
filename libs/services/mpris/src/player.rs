use std::time::Instant;
use stilra_dbus::{Type, Value};

const MICROS_PER_SECOND: f64 = 1_000_000.0;

const STATUS_PLAYING: &str = "Playing";
const STATUS_PAUSED: &str = "Paused";

stilra_dbus::proxy_properties! {
    struct ApplicationFields<'a> {
        desktop_entry: &'a str = "DesktopEntry" => String,
    }
}

stilra_dbus::proxy_properties! {
    struct PlayerFields<'a> {
        status: &'a str = "PlaybackStatus" => String,
        metadata: &'a Value = "Metadata" => Value,
        rate: f64 = "Rate" => Double,
        position: i64 = "Position" => I64,
    }
}

/// A checked `a{sv}` view for small messages that only read a few fields.
struct Fields<'a>(&'a [Value]);

impl<'a> Fields<'a> {
    fn new(value: &'a Value) -> Option<Self> {
        let Value::Array(Type::Entry(key, variant), entries) = value else {
            return None;
        };

        if **key != Type::Basic('s') || **variant != Type::Basic('v') {
            return None;
        }

        entries
            .iter()
            .all(|entry| Self::entry(entry).is_some())
            .then_some(Self(entries))
    }

    fn get(&self, key: &str) -> Option<&'a Value> {
        self.0
            .iter()
            .rev()
            .filter_map(Self::entry)
            .find_map(|(name, value)| (name == key).then_some(value))
    }

    fn entry(entry: &Value) -> Option<(&str, &Value)> {
        let Value::Entry(key, value) = entry else {
            return None;
        };

        match (&**key, &**value) {
            (Value::String(key), Value::Variant(value)) => Some((key, value)),
            _ => None,
        }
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
/// ```text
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
    /// Application desktop file ID reported by the player, when available.
    pub desktop_entry: Option<String>,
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
            desktop_entry: None,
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

    pub(crate) fn update_application(&mut self, props: &Value) {
        if let Some(fields) = Fields::new(props)
            && let Some(entry) = ApplicationFields::read_fields(|key| fields.get(key)).desktop_entry
        {
            self.desktop_entry = (!entry.is_empty()).then(|| entry.to_owned());
        }
    }

    /// Application ID for matching the player to a desktop window.
    pub fn app_id(&self) -> &str {
        self.desktop_entry.as_deref().unwrap_or_else(|| {
            self.name
                .strip_prefix("org.mpris.MediaPlayer2.")
                .and_then(|name| name.split('.').next())
                .unwrap_or_default()
        })
    }

    pub(crate) fn update(&mut self, props: &Value, artwork_filter: Option<fn(&str) -> bool>) {
        let Some(props) = Fields::new(props) else {
            return;
        };

        // Settle the position under the old rate and status before they change.
        let now = Instant::now();
        let fields = PlayerFields::read_fields(|key| props.get(key));
        self.position = fields.position.unwrap_or_else(|| self.position_us(now));
        self.anchor = now;

        if let Some(status) = fields.status {
            self.playback = parse_playback(status);
        }

        if let Some(rate) = fields.rate.filter(|rate| rate.is_finite()) {
            self.rate = rate;
        }

        if let Some(metadata) = fields.metadata.and_then(Fields::new) {
            let track_changed = self.update_metadata(metadata, artwork_filter);

            if track_changed && fields.position.is_none() {
                self.position = 0;
            }
        }
    }

    fn update_metadata(
        &mut self,
        metadata: Fields<'_>,
        artwork_filter: Option<fn(&str) -> bool>,
    ) -> bool {
        let fields = TrackFields::read_fields(|key| metadata.get(key));
        let title = fields.title.unwrap_or_default();

        if self.title != title {
            title.clone_into(&mut self.title);
        }

        let artists = fields
            .artists
            .unwrap_or_default()
            .iter()
            .filter_map(|value| match value {
                Value::String(name) => Some(name.as_str()),
                _ => None,
            });
        let mut count = 0;

        for artist in artists {
            if let Some(old) = self.artists.get_mut(count) {
                if *old != artist {
                    artist.clone_into(old);
                }
            } else {
                self.artists.push(artist.into());
            }

            count += 1;
        }

        self.artists.truncate(count);
        let art_url = fields
            .art_url
            .filter(|url| artwork_filter.is_none_or(|filter| filter(url)));

        if self.art_url.as_deref() != art_url {
            self.art_url = art_url.map(str::to_owned);
        }

        self.length_us = fields.length.filter(|length| *length >= 0);
        let track_changed = self.track.as_deref() != fields.track;

        if track_changed {
            self.track = fields.track.map(str::to_owned);
        }

        track_changed
    }
}

fn parse_playback(status: &str) -> Playback {
    match status {
        STATUS_PLAYING => Playback::Playing,
        STATUS_PAUSED => Playback::Paused,
        _ => Playback::Stopped,
    }
}
