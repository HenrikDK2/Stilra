use stilra_app::motion::{MotionPreference, Transition};

pub struct Motion {
    preference: MotionPreference,
    opened_at: Option<u64>,
    closed_at: Option<u64>,
    selection_at: Option<u64>,
    results_at: Option<u64>,
    previous_height: i32,
    now: u64,
    was_moving: bool,
}

impl Motion {
    pub fn new(height: i32) -> Self {
        Self {
            preference: MotionPreference::session(),
            opened_at: None,
            closed_at: None,
            selection_at: None,
            results_at: None,
            previous_height: height,
            now: 0,
            was_moving: false,
        }
    }

    pub fn update(&mut self, now: u64) -> (bool, Option<u64>) {
        self.now = now;
        self.opened_at.get_or_insert(now);
        let moving = [
            (self.opened_at, 130),
            (self.selection_at, 140),
            (self.results_at, 140),
            (self.closed_at, 100),
        ]
        .into_iter()
        .any(|(start, duration)| self.transition(start, duration).active(now));
        let dirty = moving || self.was_moving;
        self.was_moving = moving;

        (dirty, moving.then_some(now + 16_666_667))
    }

    pub fn close(&mut self, now: u64) {
        self.closed_at = Some(now);
    }

    pub fn closing(&self) -> bool {
        self.closed_at.is_some()
    }

    pub fn finished(&self) -> bool {
        self.closing() && !self.transition(self.closed_at, 100).active(self.now)
    }

    pub fn select(&mut self, now: u64) {
        self.selection_at = Some(now);
    }

    pub fn resize(&mut self, from: i32, now: u64) {
        self.previous_height = from;
        self.results_at = Some(now);
    }

    pub fn offset(&self) -> i32 {
        if self.closing() {
            return (16.0 * self.transition(self.closed_at, 100).ease_in(self.now)).round() as i32;
        }

        (10.0 * (1.0 - self.transition(self.opened_at, 130).ease(self.now))).round() as i32
    }

    pub fn height(&self, desired: i32) -> i32 {
        let progress = self.transition(self.results_at, 140).ease_out(self.now);
        let delta = (desired - self.previous_height) as f32 * progress;

        self.previous_height + delta.round() as i32
    }

    pub fn selection_progress(&self) -> f32 {
        0.55 + 0.45 * self.transition(self.selection_at, 140).ease_out(self.now)
    }

    fn transition(&self, start: Option<u64>, millis: u64) -> Transition {
        start.map_or(Transition::new(0, 0), |start| {
            Transition::new(start, self.preference.duration_ns(millis))
        })
    }
}
