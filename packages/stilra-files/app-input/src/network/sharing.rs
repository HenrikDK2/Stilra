use std::path::PathBuf;

use files_app_state::{App, Host};
use files_ops::devices::sharing::{Action, Error, Status};
pub use files_sharing_ui::{Effect, Here, Hit, OwnerWatch, Owners, Sharing};
use stilra_app::{
    ui::{Rect, interact::PointerHit, widgets::CopyFeedback},
    wl::{KeyEvent, PointerEvent},
};
use stilra_sys::time::monotonic_ns;

use super::{Active, browse::NetworkBrowseImpl, pointer::NetworkPointerImpl};

fn cursor(hit: PointerHit<Hit>) -> PointerHit<()> {
    match hit {
        PointerHit::Text => PointerHit::Text,
        PointerHit::Action(Hit::Outside) | PointerHit::None => PointerHit::None,
        PointerHit::Action(_) => PointerHit::Action(()),
        _ => PointerHit::None,
    }
}

pub trait SharingImpl {
    fn follow_owner_view(&mut self, open: bool);
    fn owner_view_changed(&mut self);
    fn refresh_sharing_cursor(&mut self);
    fn sharing_key(&mut self, event: KeyEvent);
    fn sharing_pointer(&mut self, event: PointerEvent);
    fn sharing_anchor(&self, path: &std::path::Path) -> Rect;
    fn anchor_sharing(&mut self);
    fn open_sharing(&mut self, path: PathBuf);
    fn request_sharing(&mut self, action: Action);
    fn sharing_reply(
        &mut self,
        token: u64,
        path: PathBuf,
        action: Action,
        result: Result<Status, Error>,
    );
    fn sharing_deadline(&mut self, now: u64) -> Option<u64>;
    fn sharing_effect(&mut self, effect: Option<Effect>);
}

impl<D: Host> SharingImpl for App<D> {
    fn follow_owner_view(&mut self, open: bool) {
        let Some(handle) = &self.network.owners else {
            return;
        };
        let result = handle.command(|watch| if open { watch.open() } else { watch.close() });
        if let Err(error) = result {
            stilra_log::info!("network", "sharing view watch failed: {error}");
        }
    }

    fn owner_view_changed(&mut self) {
        let Some(sharing) = self.network.active.sharing_mut() else {
            self.follow_owner_view(false);
            return;
        };
        if sharing.pending.is_none()
            && sharing.status.is_some()
            && let Some(people) = files_ops::devices::sharing::people_now()
        {
            if sharing.refresh_people(people) {
                self.invalidate();
                self.refresh_sharing_cursor();
            }
            return;
        }
        self.request_sharing(Action::Inspect);
    }

    fn refresh_sharing_cursor(&mut self) {
        if self.seat.pointer_focus() != Some(crate::app::window::Role::Main) {
            return;
        }
        let scale = self.window.target.scale();
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        let (x, y) = self.seat.position();
        let hit = dialog.hit(
            &mut self.text,
            scale,
            self.layout.dialog,
            (x as i32, y as i32),
        );
        dialog.pointer.track(hit.action(), monotonic_ns());
        self.set_network_cursor(cursor(hit));
    }

    fn sharing_key(&mut self, event: KeyEvent) {
        let scale = self.window.target.scale();
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        let effect = dialog.key(&mut self.text, scale, self.layout.dialog, event);
        self.sharing_effect(effect);
        self.refresh_sharing_cursor();
    }

    fn sharing_pointer(&mut self, event: PointerEvent) {
        let scale = self.window.target.scale();
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        let (hit, changed, effect) =
            dialog.pointer(&mut self.text, scale, self.layout.dialog, event);
        if event.position().is_some() {
            self.set_network_cursor(cursor(hit));
        }
        if changed || effect.is_some() {
            self.sharing_effect(effect);
            self.refresh_sharing_cursor();
        }
    }

    fn sharing_anchor(&self, path: &std::path::Path) -> Rect {
        let entries = &self.list.entries;
        let index = (path.parent() == Some(self.current()))
            .then(|| {
                let name = path.file_name()?;
                (0..entries.visible().len()).find(|&i| {
                    entries.name(entries.visible()[i]).map(std::ffi::OsStr::new) == Some(name)
                })
            })
            .flatten();
        let view = self.layout.list;
        match index.map(|i| view.cell(i, self.list.scroll)) {
            Some(cell) if cell.intersects(view.area()) => cell,
            _ => {
                let (x, y) = self.seat.position();
                Rect::new(x as i32, y as i32, 0, 0)
            }
        }
    }

    fn anchor_sharing(&mut self) {
        let Some(path) = self.network.active.sharing().map(|s| s.path.clone()) else {
            return;
        };
        let anchor = self.sharing_anchor(&path);
        if let Some(sharing) = self.network.active.sharing_mut() {
            sharing.set_anchor(anchor);
        }
    }

    fn open_sharing(&mut self, path: PathBuf) {
        if !self.prepare_network() {
            return;
        }
        let anchor = self.sharing_anchor(&path);
        let mut sharing = Sharing::new(path, anchor, self.zone.clone());
        sharing.here = self.network.here();
        self.network.active = Active::Sharing(Box::new(sharing));
        self.network.watch_here();
        self.follow_owner_view(true);
        self.drop_layout_changed();
        self.request_sharing(Action::Inspect);
    }

    fn request_sharing(&mut self, action: Action) {
        let Some(dialog) = self.network.ui.active.sharing_mut() else {
            return;
        };
        let read = matches!(action, Action::Inspect);
        if read && (dialog.pending.is_some() || self.lanes.sharing_busy()) {
            dialog.reread = true;
            return;
        }
        if dialog.pending.is_some() {
            return;
        }
        let token = crate::app::next_token();
        self.network.ui.token = token;
        let accepted = self.lanes.share(
            token,
            dialog.path.clone(),
            action.clone(),
            self.settings.hidden_mounts.clone(),
        );
        if accepted {
            dialog.pending = Some(action);
        } else {
            dialog.then = None;
            dialog.failure = Some(Error::Failed);
        }
        self.invalidate();
        self.refresh_sharing_cursor();
    }

    fn sharing_reply(
        &mut self,
        token: u64,
        path: PathBuf,
        action: Action,
        result: Result<Status, Error>,
    ) {
        let reply = self.network.finish_share(token, &path, &action, result);
        if reply.refresh_mounts {
            self.schedule_mount_refresh();
        }
        if let Some(sharing) = self.network.active.sharing() {
            let counts = sharing.trace_counts();
            self.trace.emit(format_args!(
                "files-sharing shared={} people={} refused={}",
                counts.shared, counts.people, counts.refused
            ));
        }
        let follow = reply.follow.or_else(|| {
            let sharing = self.network.active.sharing_mut()?;
            let waiting = sharing.pending.is_none() && std::mem::take(&mut sharing.reread);
            waiting.then_some(Action::Inspect)
        });
        if let Some(follow) = follow {
            self.request_sharing(follow);
        }
        if reply.redraw {
            self.invalidate();
            self.refresh_sharing_cursor();
        }
    }

    fn sharing_deadline(&mut self, now: u64) -> Option<u64> {
        let dialog = self.network.active.sharing_mut()?;
        let (_, _, until) = dialog.copied?;
        if until <= now {
            dialog.copied = None;
            self.invalidate();
            return None;
        }
        Some(until)
    }

    fn sharing_effect(&mut self, effect: Option<Effect>) {
        match effect {
            Some(Effect::Close) => self.close_network(),
            Some(Effect::Submit(action)) => self.request_sharing(*action),
            Some(Effect::Copy(line, value)) => {
                let copied = self.copy_clipboard_text(&value);
                if let Some(dialog) = self.network.active.sharing_mut() {
                    let feedback = if copied {
                        CopyFeedback::Copied
                    } else {
                        CopyFeedback::Failed
                    };
                    dialog.copied = Some((line, feedback, monotonic_ns() + 2_000_000_000));
                }
            }
            None => {}
        }
        self.invalidate();
    }
}
