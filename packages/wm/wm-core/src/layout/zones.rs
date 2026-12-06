use super::{ColumnSpan, Layout, Rect, Spacing, row_rect, spacing};

#[derive(Default)]
struct Zone {
    rect: Rect,
    rows: usize,
    next_row: usize,
    top: i32,
}

/// Reusable full-layout geometry and row placement scratch for a workspace.
#[derive(Default)]
pub(crate) struct Zones {
    columns: Vec<Zone>,
    vertical: Option<Spacing>,
}

impl Zones {
    pub(crate) fn rebuild(
        &mut self,
        layout: &Layout,
        area: Rect,
        scale: u32,
        assigned: impl Iterator<Item = usize>,
    ) {
        self.columns.clear();
        self.columns
            .resize_with(layout.columns.len(), Zone::default);

        for column in assigned {
            self.columns[column].rows += 1;
        }

        let rows = self
            .columns
            .iter()
            .map(|zone| zone.rows)
            .max()
            .unwrap_or(1)
            .max(1);
        let gaps = layout.scaled_gaps(scale);
        let vertical = spacing(area.h, rows as i32, gaps);
        let columns = layout
            .columns
            .iter()
            .enumerate()
            .map(|(index, column)| (column.weight, index));
        let mut place = |column: usize, span: ColumnSpan| {
            self.columns[column].rect = Rect::new(
                area.x + span.x,
                area.y + vertical.edge,
                span.width,
                area.h - 2 * vertical.edge,
            );
        };

        if gaps.inner == 0 && gaps.outer == 0 {
            layout.column_spans::<false, _>(area.w, gaps, columns, &mut place);
        } else {
            layout.column_spans::<true, _>(area.w, gaps, columns, &mut place);
        }

        self.vertical = Some(vertical);
    }

    pub(crate) fn rects(&self) -> impl Iterator<Item = Rect> + Clone + '_ {
        self.columns.iter().map(|zone| zone.rect)
    }

    pub(crate) fn closest(&self, x: i32) -> Option<(usize, Rect)> {
        let right = self.columns.partition_point(|zone| zone.rect.x <= x);
        let left = right.saturating_sub(1);
        let rect = self.columns.get(left)?.rect;

        if let Some(after) = self.columns.get(right)
            && after.rect.x - x < x - (rect.x + rect.w - 1)
        {
            return Some((right, after.rect));
        }

        Some((left, rect))
    }

    pub(crate) fn next_row(&mut self, column: usize) -> Rect {
        let vertical = self.vertical.as_ref().unwrap();
        let zone = &mut self.columns[column];
        let span = ColumnSpan {
            x: zone.rect.x,
            width: zone.rect.w,
        };

        let height = zone.rect.h - vertical.between * (zone.rows as i32 - 1);
        let mut rect = row_rect(
            span,
            vertical,
            height,
            zone.rows,
            zone.next_row,
            &mut zone.top,
        );
        rect.y += zone.rect.y - vertical.edge;
        zone.next_row += 1;

        rect
    }
}
