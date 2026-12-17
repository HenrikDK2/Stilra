use crate::{Brush, Rect, text::Style};

/// A centered grid of selectable, aspect-fit desktop previews.
/// The caller paints each desktop scene inside its `preview` rectangle.
/// ```text
/// use stilra_ui_core::{Rect, widgets::WorkspaceGrid};
/// let grid = WorkspaceGrid::new(Rect::new(0, 0, 1920, 1080), 10, 1.0);
/// assert_eq!(grid.preview(0).width, 288);
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WorkspaceGrid {
    output: Rect,
    grid: Rect,
    columns: i32,
    count: usize,
    width: i32,
    height: i32,
    preview_height: i32,
    gap: i32,
    inset: i32,
    text: i32,
}

impl WorkspaceGrid {
    pub fn new(output: Rect, count: usize, scale: f64) -> Self {
        let count = count.max(1);
        let columns = count.min(5) as i32;
        let rows = count.div_ceil(columns as usize) as i32;
        let scaled = |pixels| (f64::from(pixels) * scale).round() as i32;
        let gap = scaled(16).min(output.width / (columns * 4));
        let inset = scaled(8).min(output.width / (columns * 8));
        let caption = scaled(30).min(output.height / (rows * 4));
        let max_width = (output.width * 33 / 40 - gap * (columns - 1)) / columns;
        let max_height = (output.height * 3 / 4 - gap * (rows - 1)) / rows - caption - inset;
        let fit_width = (i64::from(max_height) * i64::from(output.width)
            / i64::from(output.height.max(1))) as i32;
        let width = max_width.min(scaled(480)).min(fit_width + inset * 2).max(1);
        let preview_height = (i64::from((width - inset * 2).max(0)) * i64::from(output.height)
            / i64::from(output.width.max(1))) as i32;
        let height = preview_height + caption + inset;
        let grid_width = width * columns + gap * (columns - 1);
        let grid_height = height * rows + gap * (rows - 1);
        let grid = Rect::new(
            output.x + (output.width - grid_width) / 2,
            output.y + (output.height - grid_height) / 2,
            grid_width,
            grid_height,
        );

        Self {
            output,
            grid,
            columns,
            count,
            width,
            height,
            preview_height,
            gap,
            inset,
            text: scaled(17),
        }
    }

    /// Union of the cards and the keyboard hints for a tightly packed atlas.
    pub fn bounds(self) -> Rect {
        let footer = self.footer();

        Rect::new(
            footer.x,
            self.grid.y,
            footer.width,
            footer.bottom().min(self.output.bottom()) - self.grid.y,
        )
    }

    fn footer(self) -> Rect {
        let width = self.grid.width.max((self.text * 32).min(self.output.width));

        Rect::new(
            self.output.x + (self.output.width - width) / 2,
            self.grid.bottom() + self.text * 2 / 3,
            width,
            self.text * 2,
        )
    }

    fn card(self, index: usize) -> Rect {
        let row = index as i32 / self.columns;
        let column = index as i32 % self.columns;
        let in_row = (self.count as i32 - row * self.columns).min(self.columns);
        let center = (self.columns - in_row) * (self.width + self.gap) / 2;

        Rect::new(
            self.grid.x + center + column * (self.width + self.gap),
            self.grid.y + row * (self.height + self.gap),
            self.width,
            self.height,
        )
    }

    pub fn preview(self, index: usize) -> Rect {
        let card = self.card(index);
        Rect::new(
            card.x + self.inset,
            card.y + self.inset,
            card.width - self.inset * 2,
            self.preview_height,
        )
    }

    pub fn hit(self, point: (i32, i32)) -> Option<usize> {
        (0..self.count).find(|&index| self.card(index).contains(point.0, point.1))
    }

    /// Paints the neutral and animated card states around the scene rectangles.
    pub fn paint(
        self,
        brush: &mut Brush,
        state: impl Fn(usize) -> (usize, [f32; 3]),
        enabled: bool,
    ) {
        let theme = brush.theme;

        for index in 0..self.count {
            let card = self.card(index);
            let preview = self.preview(index);
            let (workspace, [active, hover, pressed]) = state(index);
            let body = theme
                .popover
                .lerp(theme.hover, hover)
                .lerp(theme.track, pressed);
            let edge = theme
                .border
                .lerp(theme.text2, hover)
                .lerp(theme.focus, active);
            let caption = Rect::new(
                card.x,
                preview.bottom(),
                card.width,
                card.bottom() - preview.bottom(),
            );

            brush.painter.fill(card, self.inset + 3, body);
            brush.painter.ring(card, self.inset + 3, 1, edge);
            brush.painter.ring(
                card,
                self.inset + 3,
                2,
                crate::Rgba::TRANSPARENT.lerp(theme.focus, active),
            );
            let label = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
            brush.label(
                label.get(workspace).copied().unwrap_or(""),
                Style::new(self.text, 400),
                caption,
                theme.text1.lerp(theme.focus, active),
            );
        }

        let hints = if enabled {
            "Tab  Next       Esc  Cancel       Click or release Shift  Switch"
        } else {
            "Tab  Next       Esc  Cancel       Release Shift  Switch"
        };
        brush.label(
            hints,
            Style::new((self.text - 1).max(1), 400),
            self.footer(),
            theme.text1,
        );
    }
}
