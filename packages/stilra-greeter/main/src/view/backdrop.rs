//! Background wallpaper and portrait loading worker for the greeter.

use super::App;
use std::{path::PathBuf, thread};
use stilra_lock_screen::{Identity, sign_in::AccountRow, wallpaper::Wallpaper};

/// The gradient hands over to a wallpaper that arrives after the first frame.
const BACKDROP_FADE: std::time::Duration = std::time::Duration::from_millis(250);

// Keep nearby portraits alive while the row is scrolling.
const PORTRAIT_RADIUS: usize = AccountRow::CAPACITY + 2;

/// One worker at a time loads the latest selected account's backdrop.
#[derive(Default)]
pub(crate) struct Background {
    home: Option<Option<PathBuf>>,
    pub(crate) wallpaper: Option<Wallpaper>,
    pub(crate) wallpaper_revision: u64,
    pub(crate) portraits: Vec<(usize, Option<Vec<u32>>)>,
    pub(crate) manual_picture: Option<Vec<u32>>,
    revision: u64,
    loading: bool,
    /// The wallpaper replacing the gradient after the first paint.
    pub(crate) fade: Option<stilra_app::motion::Transition>,
    /// A frame has been painted, so a late wallpaper crossfades instead of popping.
    pub(super) shown: bool,
}

#[derive(Default)]
pub(crate) struct Appearance {
    wallpaper: Option<(Option<PathBuf>, Option<Wallpaper>)>,
    portraits: Vec<(usize, Option<Vec<u32>>)>,
    manual_picture: Option<Vec<u32>>,
}

impl App {
    pub(crate) fn load_wallpaper(&mut self) {
        self.background.revision += 1;
        self.background.manual_picture = None;
        self.screens.invalidate();
        self.start_wallpaper();
    }

    fn start_wallpaper(&mut self) {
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
        let manual = self.other.as_ref().map(|user| user.name.clone());
        let portraits: Vec<_> = (self.user.saturating_sub(PORTRAIT_RADIUS)
            ..(self.user + PORTRAIT_RADIUS + 1).min(self.users.len()))
            .filter(|&index| {
                !self
                    .background
                    .portraits
                    .iter()
                    .any(|(loaded, _)| *loaded == index)
            })
            .map(|index| (index, self.users[index].name.clone()))
            .collect();

        if !change_wallpaper && manual.is_none() && portraits.is_empty() {
            return;
        }

        let revision = self.background.revision;
        let mail = self.appearance.clone();
        self.background.loading = thread::Builder::new()
            .name("wallpaper".into())
            .spawn(move || {
                let assets = Appearance {
                    wallpaper: change_wallpaper.then(|| {
                        let wallpaper = match (home.as_deref(), uid) {
                            (Some(path), Some(uid)) => Wallpaper::load_for_account(Some(path), uid),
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
            .retain(|(index, _)| index.abs_diff(self.user) <= PORTRAIT_RADIUS);

        if revision != self.background.revision {
            self.start_wallpaper();
        } else {
            if let Some((home, wallpaper)) = assets.wallpaper {
                if self.background.shown
                    && self.background.wallpaper.is_none()
                    && wallpaper.is_some()
                {
                    let ns = stilra_app::animations::duration(BACKDROP_FADE);
                    self.background.fade = (ns > 0).then(|| {
                        stilra_app::motion::Transition::new(stilra_wlclient::monotonic_ns(), ns)
                    });
                }

                self.background.home = Some(home);
                self.background.wallpaper = wallpaper;
                self.background.wallpaper_revision += 1;
            }

            self.background.manual_picture = assets.manual_picture;
        }

        self.screens.invalidate();
    }
}
