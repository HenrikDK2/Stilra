//! Paints the sign-in surface of every output.

use super::{App, Result, Stage};
use stilra_lock_screen::{
    feel::Sample,
    sign_in::{
        self, Account, AccountRow, Answer, Control, OTHER_USER, PointerPaint, Surface, View,
    },
};
use stilra_wlclient::OutputId;

/// The names the output's published backdrop can have.
fn backdrop_names(names: &[(OutputId, [String; 3])], id: OutputId) -> &[String] {
    names
        .iter()
        .find(|(output, _)| *output == id)
        .map_or(&[], |(_, names)| names)
}

fn account_row_entries<'a>(
    users: &'a [super::choices::User],
    portraits: &'a [(usize, Option<Vec<u32>>)],
    visible: std::ops::Range<usize>,
    entries: &mut [Account<'a>; AccountRow::CAPACITY],
) {
    for (index, entry) in visible.zip(entries.iter_mut()) {
        *entry = Account {
            name: &users[index].shown,
            picture: portraits.iter().find_map(|(account, picture)| {
                (*account == index).then_some(picture.as_deref()).flatten()
            }),
        };
    }
}

impl App {
    fn output_names(&mut self) -> Vec<(OutputId, [String; 3])> {
        self.screens
            .outputs()
            .iter()
            .map(|output| {
                let names =
                    stilra_image::published::lookup_names(output.name(), output.description());
                (output.id(), names)
            })
            .collect()
    }

    pub(super) fn paint_sign_in(
        &mut self,
        now_ns: u64,
        (position, paced): (f32, bool),
        keyboard: Option<OutputId>,
        sample: &Sample,
    ) -> Result<bool> {
        let names = self.output_names();
        let (enabled, count) = self.paint_controls();
        let accounts = &self.accounts;
        let user = accounts.current();
        let mut entries = [Account::default(); AccountRow::CAPACITY];
        let visible = AccountRow::visible(position, accounts.users.len());
        let row = (accounts.other.is_none() && !visible.is_empty()).then(|| {
            account_row_entries(
                &accounts.users,
                &self.background.portraits,
                visible.clone(),
                &mut entries,
            );
            AccountRow::new(position, accounts.users.len(), &entries[..visible.len()])
        });
        let [clock, date] = sign_in::reading(&self.time);
        let mut view = View {
            time: &clock,
            date: &date,
            user: user.map_or("Sign in", |user| &user.shown),
            session: &self.sessions.labels[self.sessions.selected],
            sessions: &self.sessions.labels,
            menu: self.sessions.menu,
            accounts: accounts
                .picker
                .as_ref()
                .map(|picker| picker.view(&accounts.labels)),
            row,
            account_control: (self.stage == Stage::Choose).then_some(
                if accounts.users.len() > AccountRow::CAPACITY {
                    "Switch user"
                } else {
                    OTHER_USER
                },
            ),
            answer: if user.is_some() {
                Self::answer(self.stage, &self.secret, self.caps)
            } else {
                Answer::Hidden
            },
            picture: self.background.manual_picture.as_deref(),
            sleep: self.suspend,
            shake: sample.shake,
            pop: sample.pop,
            note: &self.note,
            failed: self.failed,
            focus: self.focus,
            field_focused: false,
            enabled: &enabled[..count],
            pointer: None,
        };

        let mix = self.background.mix(now_ns);
        let leaving_soon = self.stage.leaving_soon();
        let painting = &mut self.painting;
        let revision = self.background.wallpaper_revision;
        let wallpaper = &mut self.background.wallpaper;
        let painted = self
            .screens
            .paint_rows(paced, |id, screen, size, scale, memory, rows| {
                view.field_focused = keyboard == Some(id);
                screen.set_levels(sample.frame.levels);
                screen.set_backdrop_mix(mix);
                screen.expect_unblur(leaving_soon);
                screen.set_unblur(sample.frame.levels.unblur());
                view.pointer = Some(PointerPaint::scoped(
                    &self.pointer.tint,
                    id,
                    if accounts.motion.enabled() {
                        now_ns
                    } else {
                        u64::MAX
                    },
                ));
                let draw = || {
                    screen.draw_rows(
                        (Surface { size, scale }, rows),
                        memory,
                        painting,
                        &view,
                        (revision, wallpaper.as_mut(), backdrop_names(&names, id)),
                    );
                };
                if view.field_focused {
                    draw();
                } else if let Some(picker) = &accounts.picker {
                    self.secret.preserve_pointer_layout(|| {
                        picker.field_ref().preserve_pointer_layout(draw)
                    });
                } else {
                    self.secret.preserve_pointer_layout(draw);
                }
            })?
            != 0;

        if painted {
            if let Some(wallpaper) = wallpaper {
                wallpaper.compact();
            }

            self.background.painted(stilra_wlclient::monotonic_ns());
        }

        Ok(painted)
    }

    pub(super) fn paint_controls(&self) -> ([Control; Control::ALL.len()], usize) {
        let mut enabled = [Control::Answer; Control::ALL.len()];
        let mut count = 0;

        for (control, slot) in self.enabled().zip(&mut enabled) {
            *slot = control;
            count += 1;
        }

        (enabled, count)
    }
}
