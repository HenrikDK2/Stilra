//! Dock launch feedback, sampled when the layer surface can draw.

use super::Desktop;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use stilra_desktop::AppGroups;
use stilra_ui::widgets::PulseGlow;

const WAIT: Duration = Duration::from_secs(10);
const SETTLE: Duration = Duration::from_millis(180);
const FADE: Duration = Duration::from_millis(260);
const MIN_TRANSITION: Duration = Duration::from_millis(34);
const MAX_LAUNCHES: usize = 64;

enum Phase {
    Pending,
    FinishingBounce,
    Settling(Instant),
}

struct Launch {
    id: Option<u32>,
    key: String,
    resolved: bool,
    first_window: Option<u64>,
    app_image: Option<PathBuf>,
    mapped_app: Option<String>,
    expires: Instant,
    first_cycle_end: Instant,
    phase: Phase,
}

impl Launch {
    fn deadline(&self, settle: Duration, fade: Duration) -> Instant {
        match self.phase {
            Phase::Pending => self.expires + fade,
            Phase::FinishingBounce => self.first_cycle_end,
            Phase::Settling(since) => since + settle,
        }
    }
}

/// One list shared by every output, with a deadline per launch.
pub(crate) struct Launches {
    items: Vec<Launch>,
    mapped_apps: Vec<String>,
    running_images: HashMap<String, PathBuf>,
    animate: bool,
    divisor: u32,
    wait: Duration,
    settle: Duration,
    fade: Duration,
}

impl Default for Launches {
    fn default() -> Self {
        let divisor = stilra_sys::test_string!("WM_TEST_TIME_SCALE")
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(1)
            .max(1);

        Self {
            items: Vec::new(),
            mapped_apps: Vec::new(),
            running_images: HashMap::new(),
            animate: true,
            divisor,
            wait: WAIT / divisor,
            settle: (SETTLE / divisor).max(MIN_TRANSITION),
            fade: (FADE / divisor).max(MIN_TRANSITION),
        }
    }
}

impl Launches {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn started(&mut self, id: Option<u32>, key: String, app_image: Option<PathBuf>) {
        if self.items.len() == MAX_LAUNCHES {
            self.items.remove(0);
        }

        let now = stilra_sys::time::instant();
        self.items.push(Launch {
            id,
            key,
            resolved: false,
            first_window: None,
            app_image,
            mapped_app: None,
            expires: now + self.wait,
            first_cycle_end: now + PulseGlow::PERIOD / self.divisor,
            phase: Phase::Pending,
        });
    }

    pub fn matched(&mut self, id: u32) {
        if let Some(launch) = self.items.iter_mut().find(|launch| launch.id == Some(id)) {
            Self::settle(launch, stilra_sys::time::instant());
        }
    }

    pub fn matched_app_image(&mut self, id: u32, app_id: String) {
        if let Some(launch) = self.items.iter_mut().find(|launch| launch.id == Some(id)) {
            launch.mapped_app = Some(app_id);
        }
    }

    pub fn running_image(&self, ids: &[String]) -> Option<(&Path, &str)> {
        let mut images = ids.iter().filter_map(|id| {
            self.running_images
                .get_key_value(id)
                .map(|(id, path)| (path.as_path(), id.as_str()))
        });
        let first = images.next()?;

        images.all(|(path, _)| path == first.0).then_some(first)
    }

    pub fn image_for_app(&self, id: &str) -> Option<&Path> {
        self.running_images.get(id).map(PathBuf::as_path)
    }

    pub fn mapped_app(&mut self, app_id: &str) {
        if !self.is_empty() && !app_id.is_empty() {
            self.mapped_apps.push(app_id.to_owned());
        }
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|launch| launch.key.as_str())
    }

    /// Without animation callbacks, the loop still needs one wakeup to
    /// retire the next temporary tile, even if the pointer never moves.
    fn static_deadline(&self) -> Option<Instant> {
        if self.animate {
            return None;
        }
        self.items
            .iter()
            .map(|launch| launch.deadline(self.settle, Duration::ZERO))
            .min()
    }

    pub(crate) fn wakeup_ns(&self) -> Option<u64> {
        let until = self.static_deadline()?;
        let delay = until.saturating_duration_since(stilra_sys::time::instant());
        Some(stilra_wlclient::monotonic_ns().saturating_add(delay.as_nanos() as u64))
    }

    pub fn contains(&self, key: &str) -> bool {
        self.animate && self.items.iter().any(|launch| launch.key == key)
    }

    pub fn app_images(&self) -> impl Iterator<Item = &Path> {
        self.items.iter().filter_map(Self::pending_app_image)
    }

    pub fn app_image(&self, key: &str) -> Option<&Path> {
        Self::pending_app_image(self.items.iter().rev().find(|launch| launch.key == key)?)
    }

    fn pending_app_image(launch: &Launch) -> Option<&Path> {
        match launch.phase {
            Phase::Pending => launch.app_image.as_deref(),
            Phase::FinishingBounce | Phase::Settling(_) => None,
        }
    }

    pub fn glow(&self, key: &str, now: Instant) -> Option<PulseGlow> {
        if !self.animate {
            return None;
        }
        let launch = self.items.iter().rev().find(|launch| launch.key == key)?;
        let start = launch.expires - self.wait;

        Some(match launch.phase {
            Phase::FinishingBounce => {
                PulseGlow::sample((now.min(launch.first_cycle_end) - start) * self.divisor)
            }
            Phase::Pending if now < launch.expires => {
                PulseGlow::sample((now - start) * self.divisor)
            }
            Phase::Pending => {
                PulseGlow::sample(self.wait * self.divisor).fade(now - launch.expires, self.fade)
            }
            Phase::Settling(since) => {
                let glow = PulseGlow::sample((since - start) * self.divisor);
                glow.fade(now - since, self.settle)
            }
        })
    }

    fn settle(launch: &mut Launch, now: Instant) {
        if matches!(launch.phase, Phase::Pending) && now < launch.expires {
            // The first window can map before the first frame callback.
            // Keep the original bounce independent of the running indicator.
            launch.phase = if now < launch.first_cycle_end {
                Phase::FinishingBounce
            } else {
                Phase::Settling(now)
            };
        }
    }

    fn update(
        &mut self,
        apps: &mut AppGroups,
        windows: &std::collections::HashMap<wayland_client::backend::ObjectId, super::Toplevel>,
    ) -> bool {
        if self.is_empty() {
            self.mapped_apps.clear();
            return false;
        }

        let mut regroup = false;
        let now = stilra_sys::time::instant();

        for launch in &mut self.items {
            if !launch.resolved {
                launch.key = apps.app_key(&launch.key);
                launch.resolved = true;
                regroup = true;

                // A fast client may map before the spawn worker reaches the panel loop.
                if let Some(first_window) = launch.first_window
                    && windows.values().any(|window| {
                        window.seq >= first_window
                            && !window.app.is_empty()
                            && apps.app_key(&window.app) == launch.key
                    })
                {
                    Self::settle(launch, now);
                }
            }
        }

        for app_id in self.mapped_apps.drain(..) {
            let key = apps.app_key(&app_id);

            if let Some(launch) = self.items.iter_mut().rev().find(|launch| launch.key == key) {
                Self::settle(launch, now);
            }

            if let Some(launch) = self.items.iter_mut().rev().find(|launch| {
                now < launch.expires
                    && launch.mapped_app.is_none()
                    && launch.app_image.as_deref().is_some_and(|path| {
                        [path.file_name(), path.file_stem()]
                            .into_iter()
                            .flatten()
                            .any(|name| name.eq_ignore_ascii_case(app_id.as_str()))
                    })
            }) {
                // Some clients map without redeeming the activation token.
                launch.mapped_app = Some(app_id);
                Self::settle(launch, now);
            }
        }

        for launch in &mut self.items {
            if let Some(app) = &launch.mapped_app
                && let Some(path) = &launch.app_image
                && windows.values().any(|window| &window.app == app)
            {
                self.running_images.insert(app.clone(), path.clone());
                launch.mapped_app = None;
                regroup = true;
            }
        }

        let before = self.items.len();

        if regroup {
            let mut newest = before;

            while let Some(index) = newest.checked_sub(1) {
                if self.items[index + 1..]
                    .iter()
                    .any(|other| other.key == self.items[index].key)
                {
                    self.items.remove(index);
                }

                newest = index;
            }
        }

        let fade = if self.animate {
            self.fade
        } else {
            Duration::ZERO
        };
        self.items
            .retain(|launch| now < launch.deadline(self.settle, fade));

        regroup || before != self.items.len()
    }
}

impl Desktop {
    pub(crate) fn prune_running_image(&mut self, app: &str) {
        if self.launches.running_images.contains_key(app)
            && !self.windows.values().any(|window| window.app == app)
        {
            self.launches.running_images.remove(app);
        }
    }

    pub(crate) fn next_window_sequence(&self) -> u64 {
        self.next_seq
    }

    pub(crate) fn local_launch_started(
        &mut self,
        app_id: String,
        first_window: u64,
        app_image: Option<PathBuf>,
    ) {
        self.launches.started(None, app_id, app_image);

        if let Some(launch) = self.launches.items.last_mut() {
            launch.first_window = Some(first_window);
        }
    }

    pub fn update_launches(&mut self, apps: &mut AppGroups, animate: bool) {
        self.changed |= self.launches.animate != animate && !self.launches.is_empty();
        self.launches.animate = animate;
        self.changed |= self.launches.update(apps, &self.windows);
    }
}

#[cfg(test)]
#[path = "launch/tests.rs"]
mod tests;
