use super::{Areas, BindUi, Edit, GAP, Hit, MAX_ROWS, REMEMBER, SEARCH, Zone};
use crate::ui::painter::Painter;
use stilra_ui::{
    IconKind, Rect,
    interact::State,
    text::Style,
    widgets::{Button, Checkbox, IconDisc, Kind, Modal, TextField},
};

pub(super) const BODY: Style = Style::new(14, 400);
const WIDTH: i32 = 480;
const HEADER: i32 = 56;
const LINE: i32 = Modal::BODY_LINE;

impl BindUi {
    pub fn paint(
        &mut self,
        painter: &mut Painter<'_>,
        width: i32,
        height: i32,
        keyboard: bool,
        now: u64,
    ) {
        let backdrop = Rect::new(0, 0, width, height);
        let width = Modal::centered(backdrop, WIDTH, 0).width;
        let scale = painter.scale();
        let requester = if self.app_id.trim().is_empty() {
            "Unknown app"
        } else {
            &self.app_id
        };
        let name = painter
            .text
            .wrap(
                requester,
                BODY.scaled(scale),
                scale.physical((width - 2 * Modal::INSET - HEADER - 2).max(1)),
                5,
            )
            .to_vec();
        let spacing = 16;
        let mut header = name.len() as i32 * LINE + spacing;
        if !self.manage {
            header += spacing + LINE + if self.focus_available { LINE } else { 0 };
        }
        let search = self.search_shown();
        let extra = header
            + if search { SEARCH + GAP } else { 0 }
            + if self.manage { 0 } else { 12 + REMEMBER };
        // Size the visible list after wrapping the requester and reserving the footer.
        let room = height - 16 - Modal::new(backdrop, width, 1, extra).bounds().height;
        let row_height = self.row_height(&mut painter.brush(), width - 2 * Modal::INSET);
        self.rows = (room / row_height).clamp(1, MAX_ROWS as i32) as usize;
        self.focus_row(self.row);
        let rows = row_height * self.items.len().clamp(1, self.rows) as i32;
        let modal = Modal::new(backdrop, width, 1, extra + rows);
        modal.paint_card(&mut painter.brush());
        self.paint_header(painter, modal, &name);

        let content = modal.content();
        let top = content.y + header;
        let search = search.then(|| Rect::new(content.x, top, content.width, SEARCH));
        let top = search.map_or(top, |area| area.bottom() + GAP);
        let rows = Rect::new(content.x, top, content.width, rows);
        let [deny, allow] = modal.buttons();
        let areas = Areas {
            search,
            rows,
            row_height,
            remember: Rect::new(content.x, rows.bottom() + 12, content.width, REMEMBER),
            deny,
            allow,
        };
        self.areas = Some(areas);
        if let Some(search) = search {
            TextField::new(search)
                .rounded(8, 12)
                .style(BODY)
                .placeholder("Search shortcuts")
                .paint(
                    &mut painter.brush(),
                    &self.query,
                    keyboard && self.edit == Edit::Search,
                );
        }
        self.paint_rows(painter, &areas, now);
        if !self.manage {
            Checkbox::new(areas.remember, self.remember)
                .label("Remember approval")
                .pointer_tint(self.feedback.amount(Hit::Remember, now))
                .paint(&mut painter.brush(), self.state(Zone::Remember));
        }
        self.paint_buttons(painter, &areas, now);
    }

    fn paint_header(&self, painter: &mut Painter<'_>, modal: Modal, name: &[String]) {
        let mut brush = painter.brush();
        let theme = brush.theme;
        let title = modal.title();
        let icon = Rect::new(title.x, title.y, 44, 44);
        brush.tint(icon, 12, theme.accent, 0.12);
        IconDisc::new(icon, IconKind::Keyboard, 0)
            .size(28)
            .fill(Default::default())
            .ink(theme.accent)
            .paint(&mut brush);
        let x = title.x + HEADER;
        let label = Rect::new(x, title.y, title.width - HEADER, title.height);
        brush.label_left("Global shortcuts", Modal::TITLE, label, theme.text1);
        if self.matches.len() > self.rows {
            let end = (self.first + self.rows).min(self.matches.len());
            let range = if self.rows == 1 {
                format!("{} of {}", end, self.matches.len())
            } else {
                format!("{}–{} of {}", self.first + 1, end, self.matches.len())
            };
            brush.label_right(&range, Modal::BODY, title, theme.text2);
        }
        let mut y = modal.content().y;
        for line in name {
            brush.label_left(line, BODY, Rect::new(x, y, label.width, LINE), theme.text2);
            y += LINE;
        }
        if !self.manage {
            let question = Rect::new(title.x, y + 16, title.width, LINE);
            brush.label_left(
                "Allow these shortcuts in other apps?",
                BODY,
                question,
                theme.text1,
            );
            if self.focus_available {
                let note = Rect {
                    y: question.bottom(),
                    ..question
                };
                brush.label_left(
                    "The app’s own shortcuts still work in focus.",
                    Modal::BODY,
                    note,
                    theme.text2,
                );
            }
        }
    }

    fn state(&self, zone: Zone) -> State {
        State {
            focus: self.zone == zone && self.edit != Edit::Search,
            ..State::default()
        }
    }

    fn paint_buttons(&self, painter: &mut Painter<'_>, areas: &Areas, now: u64) {
        Button::new(areas.deny, if self.manage { "Cancel" } else { "Deny" })
            .kind(Kind::Secondary)
            .pointer_tint(self.feedback.amount(Hit::Deny, now))
            .paint(&mut painter.brush(), self.state(Zone::Deny));
        Button::new(
            areas.allow,
            if self.manage {
                "Save"
            } else {
                "Allow globally"
            },
        )
        .kind(Kind::Primary)
        .pointer_tint(self.feedback.amount(Hit::Allow, now))
        .paint(&mut painter.brush(), self.state(Zone::Allow));
    }
}
