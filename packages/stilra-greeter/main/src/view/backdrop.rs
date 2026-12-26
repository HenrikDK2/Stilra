//! Background wallpaper and portrait loading worker for the greeter.

use super::App;
use std::{path::PathBuf, thread};
use stilra_app::motion::Transition;
use stilra_lock_screen::{
    Identity,
    sign_in::AccountRow,
    wallpaper::{Monitor, Wallpaper},
};

/// The gradient hands over to a wallpaper that arrives after the first frame.
const BACKDROP_FADE: std::time::Duration = std::time::Duration::from_millis(250);

// Keep nearby portraits alive while the row is scrolling.
const PORTRAIT_RADIUS: usize = AccountRow::CAPACITY + 2;

/// One worker at a time loads the latest selected account's backdrop.
#[derive(Default)]
pub(crate) struct Background {
    home: Option<Option<PathBuf>>,
    /// The monitors the current wallpaper was looked up for.
    monitors: Vec<Monitor>,
    pub(crate) wallpaper: Option<Wallpaper>,
    pub(crate) wallpaper_revision: u64,
    pub(crate) portraits: Vec<(usize, Option<Vec<u32>>)>,
    pub(crate) manual_picture: Option<Vec<u32>>,
    revision: u64,
    loading: bool,
    /// The wallpaper replacing the gradient after the first paint.
    fade: Fade,
    /// Whether the sharp backdrops are ready for the exit.
    exit_expected: bool,
    /// A frame has been painted, so a late wallpaper crossfades instead of popping.
    shown: bool,
}

/// How a wallpaper that arrives late replaces the gradient.
#[derive(Clone, Copy, Default)]
enum Fade {
    #[default]
    None,
    /// The next paint blurs the wallpaper, which takes many frames' time on a large output, and
    /// still shows only the gradient. The fade of this many nanoseconds starts after it.
    Blurring(u64),
    Running(Transition),
}

impl Background {
    /// How far the wallpaper has replaced the gradient.
    pub(crate) fn mix(&self, now_ns: u64) -> f32 {
        match self.fade {
            Fade::None => 1.0,
            Fade::Blurring(_) => 0.0,
            Fade::Running(fade) => fade.ease_out(now_ns),
        }
    }

    /// A paint finished at `now_ns`.
    pub(crate) fn painted(&mut self, now_ns: u64) {
        self.shown = true;

        if let Fade::Blurring(ns) = self.fade {
            self.fade = Fade::Running(Transition::new(now_ns, ns));
        }
    }

    /// Whether the monitors must get their sharp backdrop ready now, or may free it.
    pub(super) fn expect_exit(&mut self, expected: bool) -> bool {
        std::mem::replace(&mut self.exit_expected, expected) != expected
    }

    /// Whether the fade still needs frames, and whether this is the first one after it.
    pub(super) fn advance(&mut self, now_ns: u64) -> (bool, bool) {
        match self.fade {
            Fade::None => (false, false),
            Fade::Running(fade) if !fade.active(now_ns) => {
                self.fade = Fade::None;
                (false, true)
            }
            _ => (true, false),
        }
    }
}

#[derive(Default)]
pub(crate) struct Appearance {
    wallpaper: Option<(Option<PathBuf>, Option<Wallpaper>)>,
    portraits: Vec<(usize, Option<Vec<u32>>)>,
    manual_picture: Option<Vec<u32>>,
}

impl App {
    /// Looks again when a monitor came whose own picture nobody looked for yet.
    pub(crate) fn follow_monitors(&mut self) {
        let known = &self.background.monitors;
        let new = |output: &stilra_wlclient::Output| {
            !known
                .iter()
                .any(|monitor| matches_monitor(monitor, output.name(), output.description()))
        };

        if !self.background.loading && !known.is_empty() && self.screens.outputs().iter().any(new) {
            self.background.home = None;
            self.load_wallpaper();
        }
    }

    pub(crate) fn load_wallpaper(&mut self) {
        self.background.revision += 1;
        self.background.manual_picture = None;
        self.screens.invalidate_content();
        self.start_wallpaper();
    }

    pub(crate) fn backdrop_painted(&mut self) {
        stilra_sys::test_only! {
            let first = !self.background.shown;
        }
        self.background.painted(stilra_wlclient::monotonic_ns());
        stilra_sys::test_only! {
            if first && stilra_sys::test_var!("WM_TEST_LATE_WALLPAPER").as_deref() == Some("1".as_ref()) {
                self.start_wallpaper();
            }
        }
    }

    fn start_wallpaper(&mut self) {
        stilra_sys::test_only! {
            if !self.background.shown && stilra_sys::test_var!("WM_TEST_LATE_WALLPAPER").as_deref() == Some("1".as_ref()) {
                return;
            }
        }

        if self.background.loading {
            return;
        }

        let selected = self.selected_user();
        let uid = selected.and_then(|user| user.uid);
        let home = selected.and_then(|user| user.home.as_ref());
        let change_wallpaper = self
            .background
            .home
            .as_ref()
            .is_none_or(|loaded| loaded.as_ref() != home);
        let home = home.cloned();
        let manual = self.accounts.other.as_ref().map(|user| user.name.clone());
        let portraits: Vec<_> = (self.accounts.selected.saturating_sub(PORTRAIT_RADIUS)
            ..(self.accounts.selected + PORTRAIT_RADIUS + 1).min(self.accounts.users.len()))
            .filter(|&index| {
                !self
                    .background
                    .portraits
                    .iter()
                    .any(|(loaded, _)| *loaded == index)
            })
            .map(|index| (index, self.accounts.users[index].name.clone()))
            .collect();

        if !change_wallpaper && manual.is_none() && portraits.is_empty() {
            return;
        }

        let revision = self.background.revision;

        if change_wallpaper {
            let outputs = self.screens.outputs().iter();
            self.background.monitors = outputs
                .map(|output| Monitor {
                    connector: output.name().to_owned(),
                    description: output.description().to_owned(),
                })
                .collect();
        }

        let monitors = self.background.monitors.clone();
        let mail = self.appearance.clone();
        self.background.loading = thread::Builder::new()
            .name("wallpaper".into())
            .spawn(move || {
                let assets = Appearance {
                    wallpaper: change_wallpaper.then(|| {
                        let wallpaper = match (home.as_deref(), uid) {
                            (Some(path), Some(uid)) => {
                                Wallpaper::load_for_monitors(Some(path), uid, &monitors)
                            }
                            _ => Wallpaper::load(None),
                        };
                        (home, wallpaper)
                    }),
                    manual_picture: manual.as_deref().and_then(Identity::account_picture),
                    portraits: portraits
                        .into_iter()
                        .map(|(index, name)| (index, Identity::account_picture(&name)))
                        .collect(),
                };

                let _ = mail.send((revision, assets));
            })
            .is_ok();
    }

    pub(crate) fn appearance_loaded(&mut self, revision: u64, assets: Appearance) {
        self.background.loading = false;
        self.background.portraits.extend(assets.portraits);
        self.background
            .portraits
            .retain(|(index, _)| index.abs_diff(self.accounts.selected) <= PORTRAIT_RADIUS);

        if revision != self.background.revision {
            self.start_wallpaper();
        } else {
            if let Some((home, wallpaper)) = assets.wallpaper {
                if self.background.shown
                    && self.background.wallpaper.is_none()
                    && wallpaper.is_some()
                {
                    let ns = stilra_app::animations::duration(BACKDROP_FADE);
                    self.background.fade = if ns > 0 {
                        Fade::Blurring(ns)
                    } else {
                        Fade::None
                    };
                }

                self.background.home = Some(home);
                self.background.wallpaper = wallpaper;
                self.background.wallpaper_revision += 1;
                self.screens.invalidate();
            }

            self.background.manual_picture = assets.manual_picture;
        }

        self.screens.invalidate_content();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_wallpaper_fades_for_its_whole_time_after_it_was_blurred() {
        let mut background = Background {
            fade: Fade::Blurring(250),
            ..Background::default()
        };

        // However long the blur takes, the paint that makes it still shows the gradient.
        assert_eq!(background.mix(1_000), 0.0);
        assert_eq!(background.advance(1_000), (true, false));
        background.painted(1_170);
        assert_eq!(background.mix(1_170), 0.0);
        assert!((0.1..0.9).contains(&background.mix(1_230)));
        background.painted(1_230);
        assert_eq!(background.advance(1_419), (true, false));

        // One paint at full wallpaper, then nothing.
        assert_eq!(background.advance(1_420), (false, true));
        assert_eq!(background.mix(1_420), 1.0);
        assert_eq!(background.advance(1_430), (false, false));
    }
}

fn matches_monitor(monitor: &Monitor, name: &str, description: &str) -> bool {
    monitor.connector == name && monitor.description == description
}
#[test]
fn replacement_on_existing_connector_requires_reload() {
    let monitor = Monitor {
        connector: "DP-1".into(),
        description: "Desk".into(),
    };
    assert!(matches_monitor(&monitor, "DP-1", "Desk"));
    assert!(!matches_monitor(&monitor, "DP-1", "Projector"));
}
