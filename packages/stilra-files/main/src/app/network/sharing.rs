use std::{io, path::PathBuf};

use files_ops::devices::sharing::{Action, Error, Status};
pub(super) use files_sharing_ui::{Effect, Here, Hit, OwnerWatch, Owners, Sharing};
use stilra_app::{
    Runtime,
    ui::{Rect, interact::PointerHit, widgets::CopyFeedback},
    wl::{KeyEvent, PointerEvent},
};
use stilra_sys::time::monotonic_ns;

use super::{Active, App, Network};

pub(super) struct ShareReply {
    pub(super) refresh_mounts: bool,
    pub(super) redraw: bool,
    pub(super) follow: Option<Action>,
}

fn cursor(hit: PointerHit<Hit>) -> PointerHit<()> {
    match hit {
        PointerHit::Text => PointerHit::Text,
        PointerHit::Action(Hit::Outside) | PointerHit::None => PointerHit::None,
        PointerHit::Action(_) => PointerHit::Action(()),
        _ => PointerHit::None,
    }
}

impl Network {
    pub(super) fn finish_share(
        &mut self,
        token: u64,
        path: &std::path::Path,
        action: &Action,
        result: Result<Status, Error>,
    ) -> ShareReply {
        // Samba may have changed even if confirmation failed or the popover is gone.
        let refresh_mounts = matches!(action, Action::Apply { .. });
        let current_token = self.ui.token;
        let dialog = self.ui.active.sharing_mut().filter(|d| {
            current_token == token && d.path == path && d.pending.as_ref() == Some(action)
        });
        let Some(dialog) = dialog else {
            return ShareReply {
                refresh_mounts,
                redraw: false,
                follow: None,
            };
        };
        let follow = dialog.receive(action, result);
        ShareReply {
            refresh_mounts,
            redraw: true,
            follow,
        }
    }
}

impl App {
    pub(in crate::app) fn register_owner_watch(
        &mut self,
        runtime: &mut Runtime<'static, Self>,
    ) -> io::Result<()> {
        let handle = runtime.attach(OwnerWatch::default(), |app, ()| {
            app.owner_view_changed();
            Ok(())
        })?;
        self.network.owners = Some(handle);
        Ok(())
    }

    pub(in crate::app::network) fn follow_owner_view(&mut self, open: bool) {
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

    pub(in crate::app::network) fn refresh_sharing_cursor(&mut self) {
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

    pub(in crate::app::network) fn sharing_key(&mut self, event: KeyEvent) {
        let scale = self.window.target.scale();
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        let effect = dialog.key(&mut self.text, scale, self.layout.dialog, event);
        self.sharing_effect(effect);
        self.refresh_sharing_cursor();
    }

    pub(in crate::app::network) fn sharing_pointer(&mut self, event: PointerEvent) {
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

    pub(in crate::app) fn anchor_sharing(&mut self) {
        let Some(path) = self.network.active.sharing().map(|s| s.path.clone()) else {
            return;
        };
        let anchor = self.sharing_anchor(&path);
        if let Some(sharing) = self.network.active.sharing_mut() {
            sharing.set_anchor(anchor);
        }
    }

    pub(in crate::app) fn open_sharing(&mut self, path: PathBuf) {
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

    pub(super) fn request_sharing(&mut self, action: Action) {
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

    pub(in crate::app) fn sharing_reply(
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
            let (shared, people, refused) = sharing.trace_counts();
            self.trace.emit(format_args!(
                "files-sharing shared={shared} people={people} refused={refused}"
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

    pub(in crate::app::network) fn sharing_deadline(&mut self, now: u64) -> Option<u64> {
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
