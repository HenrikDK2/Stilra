use super::dialog::{Dialog, NoticeKind};
use stilra_app::{Size, overlay::PointerPaint};
use stilra_ui::{
    Brush, IconKind, Rect,
    interact::State,
    text::Style,
    widgets::{
        CredentialDialog, DialogActions, DialogHeading, Disclosure, Dropdown, FormNotice,
        LabeledInput, Modal,
    },
};

/// The shared Modal width and inset, so every prompt matches the portal dialogs.
pub(super) const WIDTH: u32 = Modal::WIDTH as u32;
const UNIT: i32 = 4;
const PAD: i32 = Modal::INSET;
const ACTIONS: i32 = Modal::ACTIONS;
const GAP: i32 = 2 * UNIT;
const CONTROL_HEIGHT: i32 = 9 * UNIT;
const CAPTION_HEIGHT: i32 = 6 * UNIT;
const DETAIL_HEIGHT: i32 = 5 * UNIT;
const MAX_DETAIL_ROWS: usize = 8;

pub fn size(dialog: &Dialog) -> Size {
    let rows = Rows::new(DialogHeading::MAX_HEIGHT, detail_height(dialog), true);

    Size::new(WIDTH, rows.height() as u32)
}

fn detail_height(dialog: &Dialog) -> i32 {
    (1 + dialog.request.challenge.details.len()).min(MAX_DETAIL_ROWS) as i32 * DETAIL_HEIGHT
}

struct Rows {
    identity: i32,
    field: i32,
    details: i32,
    notice: i32,
    actions: i32,
}

impl Rows {
    fn new(heading_height: i32, detail_height: i32, notice: bool) -> Self {
        let identity = PAD + heading_height + GAP;
        let field = identity + CONTROL_HEIGHT + GAP + DETAIL_HEIGHT;
        let details = field + CONTROL_HEIGHT + GAP;
        let notice_y = details + CAPTION_HEIGHT + detail_height + GAP;
        let actions = notice_y - GAP + PAD + i32::from(notice) * (GAP + CAPTION_HEIGHT);

        Self {
            identity,
            field,
            details,
            notice: notice_y,
            actions,
        }
    }

    fn height(&self) -> i32 {
        self.actions + ACTIONS + PAD
    }
}

#[derive(Clone, Copy, Default)]
pub struct Layout {
    pub controls: [Rect; 5],
    pub next_page: Rect,
}

impl Layout {
    pub fn options(&self, selected: usize, count: usize) -> impl Iterator<Item = (usize, Rect)> {
        Dropdown::new(self.controls[1], count).options(selected)
    }
}

fn custom_prompt(dialog: &Dialog) -> Option<&str> {
    let (prompt, visible) = dialog.prompt.as_ref()?;
    (*visible
        || !prompt
            .trim()
            .trim_end_matches(':')
            .trim_end()
            .eq_ignore_ascii_case("password"))
    .then_some(prompt)
}

pub fn paint(
    dialog: &Dialog,
    brush: &mut Brush,
    size: Size,
    focused: bool,
    pointer: PointerPaint<'_>,
) -> Layout {
    let area = Rect::new(0, 0, size.width as i32, size.height as i32);
    let width = (area.width - PAD * 2).max(0);
    let challenge = &dialog.request.challenge;
    let heading = DialogHeading::new(
        IconKind::Lock,
        "Administrator authentication",
        &challenge.message,
    )
    .wrap(brush, width);
    let prompt = custom_prompt(dialog);

    let busy = dialog.prompt.is_none();

    let notice = if busy {
        "Authenticating…"
    } else if dialog.notice.is_empty() && dialog.retry {
        "Authentication failed. Try again."
    } else {
        &dialog.notice
    };

    let detail_height = dialog.details.height(detail_height(dialog));
    let rows = Rows::new(heading.height(), detail_height, !notice.is_empty());
    let panel = CredentialDialog::new(area, rows.height());
    let row = |y, h| panel.row(y, h);
    panel.paint(brush);

    heading.paint(brush, row(PAD, heading.height()));
    let info = row(rows.details, CAPTION_HEIGHT);
    let focus = |index| State {
        focus: dialog.focus == index,
        ..State::default()
    };

    CredentialDialog::hover(brush, info, 8, pointer.amount(0));
    Disclosure::new(info, "Details", dialog.details.open())
        .open_amount(dialog.details.amount())
        .paint(brush, focus(0));

    let next_page = paint_details(
        brush,
        row(rows.details + CAPTION_HEIGHT, detail_height),
        dialog,
        pointer.amount(5),
    );

    let identity = row(rows.identity, CONTROL_HEIGHT);
    let picker = Dropdown::new(identity, challenge.users.len());
    picker.paint(brush, &challenge.users[dialog.user].display, focus(1));
    CredentialDialog::hover(brush, identity, 8, pointer.amount(1));
    let field = LabeledInput::new(
        row(rows.field - DETAIL_HEIGHT, CONTROL_HEIGHT + DETAIL_HEIGHT),
        prompt.unwrap_or("Password"),
    );
    let answer = field.input();
    field.paint_secret(
        brush,
        &dialog.answer,
        dialog.prompt.as_ref().is_some_and(|(_, visible)| *visible),
        dialog.retry,
        focused && !busy && dialog.picker.is_none() && dialog.focus == 2,
    );

    if !notice.is_empty() {
        let feedback = if !busy && (dialog.retry || dialog.notice_kind == NoticeKind::Error) {
            FormNotice::Error(notice)
        } else {
            FormNotice::Info(notice)
        };
        feedback.paint(brush, row(rows.notice, CAPTION_HEIGHT));
    }

    let mut actions = DialogActions::new("Authenticate")
        .enabled(dialog.can_submit())
        .focus(dialog.focus.checked_sub(3))
        .pointer_tint([pointer.amount(3), pointer.amount(4)]);

    if busy {
        actions = actions.busy("Authenticating…");
    }

    let [cancel, submit] = actions.paint(brush, row(rows.actions, ACTIONS));

    if let Some(selected) = dialog.picker {
        picker.paint_options(brush, selected, |index| &challenge.users[index].display);

        for (index, area) in picker.options(selected) {
            CredentialDialog::hover(brush, area, 8, pointer.amount(5 + index));
        }
    }

    Layout {
        controls: [info, identity, answer, cancel, submit],
        next_page,
    }
}

const PAGE_ROWS: usize = MAX_DETAIL_ROWS - 1;

impl Dialog {
    pub(super) fn detail_pages(&self) -> usize {
        let count = 1 + self.request.challenge.details.len();
        if count <= MAX_DETAIL_ROWS {
            1
        } else {
            count.div_ceil(PAGE_ROWS)
        }
    }
    fn detail_rows(&self) -> impl Iterator<Item = &str> {
        let challenge = &self.request.challenge;
        std::iter::once(challenge.action.as_str())
            .chain(challenge.details.iter().map(String::as_str))
            .skip(self.detail_page * PAGE_ROWS)
            .take(if self.detail_pages() > 1 {
                PAGE_ROWS
            } else {
                MAX_DETAIL_ROWS
            })
    }
}

fn paint_details(brush: &mut Brush, area: Rect, dialog: &Dialog, hover: f32) -> Rect {
    let clip = brush.painter.clip();
    brush.painter.set_clip(clip.intersection(area));
    let rows = dialog.detail_rows();

    for (index, line) in rows
        .take((area.height as usize).div_ceil(DETAIL_HEIGHT as usize))
        .enumerate()
    {
        let row = Rect::new(
            area.x,
            area.y + index as i32 * DETAIL_HEIGHT,
            area.width,
            DETAIL_HEIGHT,
        );
        brush.label_left(line, Style::new(12, 400), row, brush.theme.text2);
    }

    let next = if dialog.detail_pages() > 1 && area.height == MAX_DETAIL_ROWS as i32 * DETAIL_HEIGHT
    {
        let row = Rect::new(
            area.x,
            area.bottom() - DETAIL_HEIGHT,
            area.width,
            DETAIL_HEIGHT,
        );
        CredentialDialog::hover(brush, row, 4, hover);
        brush.label_left(
            &format!(
                "Next page  ·  {} / {}  ·  ↑ ↓",
                dialog.detail_page + 1,
                dialog.detail_pages()
            ),
            Style::new(12, 500),
            row,
            brush.theme.accent_text,
        );
        row
    } else {
        Rect::default()
    };

    brush.painter.set_clip(clip);
    next
}

#[cfg(test)]
mod tests;
