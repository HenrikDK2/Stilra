use shared_dbus::Value;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Playback {
    Playing,
    Paused,
    #[default]
    Stopped,
}

/// Position is anchored to the last property or seek event.
#[derive(Debug)]
pub struct Player {
    pub name: String,
    pub title: String,
    pub artists: Vec<String>,
    pub art_url: Option<String>,
    pub length_us: Option<i64>,
    pub playback: Playback,
    pub rate: f64,
    pub(crate) owner: String,
    pub(crate) ready: bool,
    position: i64,
    anchor: Instant,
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

    pub fn position_us(&self, now: Instant) -> i64 {
        let elapsed = if self.playback == Playback::Playing {
            now.saturating_duration_since(self.anchor).as_secs_f64() * 1_000_000.0 * self.rate
        } else {
            0.0
        };
        self.position
            .saturating_add(elapsed as i64)
            .clamp(0, self.length_us.unwrap_or(i64::MAX))
    }

    pub(crate) fn seek(&mut self, pos: i64) {
        self.position = pos;
        self.anchor = Instant::now();
    }

    pub(crate) fn update(&mut self, props: &Value) {
        let Ok(props) = props.as_dict_sv() else {
            return;
        };
        self.seek(self.position_us(Instant::now()));
        if let Some(Value::String(status)) = props.get("PlaybackStatus") {
            self.playback = match status.as_str() {
                "Playing" => Playback::Playing,
                "Paused" => Playback::Paused,
                _ => Playback::Stopped,
            };
        }
        if let Some(Value::Double(rate)) = props.get("Rate")
            && rate.is_finite()
        {
            self.rate = *rate
        }
        if let Some(meta) = props.get("Metadata").and_then(|v| v.as_dict_sv().ok()) {
            self.title = match meta.get("xesam:title") {
                Some(Value::String(s)) => s.clone(),
                _ => String::new(),
            };
            self.artists = match meta.get("xesam:artist") {
                Some(Value::Array(_, v)) => v
                    .iter()
                    .filter_map(|v| match v {
                        Value::String(s) => Some(s.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => vec![],
            };
            self.art_url = match meta.get("mpris:artUrl") {
                Some(Value::String(s)) if s.starts_with("file://") => Some(s.clone()),
                _ => None,
            };
            self.length_us = match meta.get("mpris:length") {
                Some(Value::I64(n)) if *n >= 0 => Some(*n),
                _ => None,
            };
            let track = match meta.get("mpris:trackid") {
                Some(Value::Path(path)) => Some(path.clone()),
                _ => None,
            };
            if track != self.track {
                self.seek(0);
                self.track = track
            }
        }
        if let Some(Value::I64(pos)) = props.get("Position") {
            self.seek(*pos)
        }
    }
}
