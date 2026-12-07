use stilra_app::motion::{MotionPreference, Transition};

pub struct Motion {
    preference: MotionPreference,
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
            selection_at: None,
            results_at: None,
            previous_height: height,
            now: 0,
            was_moving: false,
        }
    }

    pub fn update(&mut self, now: u64) -> (bool, Option<u64>) {
        self.now = now;
        let moving = [(self.selection_at, 140), (self.results_at, 140)]
            .into_iter()
            .any(|(start, duration)| self.transition(start, duration).active(now));
        let dirty = moving || self.was_moving;
        self.was_moving = moving;

        (dirty, moving.then_some(now + 16_666_667))
    }

    pub fn select(&mut self, now: u64) {
        self.selection_at = Some(now);
    }

    pub fn resize(&mut self, from: i32, now: u64) {
        self.previous_height = from;
        self.results_at = Some(now);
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
