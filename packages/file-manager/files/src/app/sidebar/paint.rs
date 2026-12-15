use super::{Rect, Row, Sections, Sidebar, devices, layout, network, places};
use crate::app::Input;
use std::path::Path;
use stilra_app::ui::{Brush, IconKind, interact::State, text::Style, widgets::TreeRow};

impl Sidebar {
    pub(in crate::app) fn paint(
        &self,
        brush: &mut Brush,
        area: Rect,
        current: &Path,
        (input, browsing): (&Input, bool),
        tint: &impl Fn(Rect) -> f32,
    ) {
        let clip = brush.painter.clip();
        if !area.intersects(clip) {
            return;
        }
        let viewport = area.intersection(clip);
        let mut index = 0;
        let mut bookmark = 0;
        let active = self.active_share(current);
        let selection = |path: &Path| {
            if browsing || active.is_some() {
                0.
            } else {
                self.selection.amount(path, current)
            }
        };

        for (bounds, visible, row) in self.layout(area).1 {
            let full = bounds == visible;
            let focused = full
                && !browsing
                && input.keyboard_navigation()
                && input.sidebar_focused
                && input.sidebar_cursor == index;
            index += usize::from(full);
            let hidden = matches!(row, Row::Bookmark(_)) && {
                bookmark += 1;
                self.edits.gap.hidden(bookmark - 1)
            };
            if hidden || !visible.intersects(viewport) {
                continue;
            }

            brush.painter.set_clip(if full {
                viewport
            } else {
                visible.intersection(viewport)
            });
            let strength = if full { tint(bounds) } else { 0. };
            let rect = if matches!(row, Row::Section(..)) {
                bounds
            } else {
                layout::child(bounds)
            };
            match row {
                Row::Section(section, title) => {
                    Sections::paint_highlight(brush, rect, false, strength);
                    let heading = TreeRow::new(Rect::new(area.x, rect.y, area.width, rect.height));
                    heading.disclosure(brush, self.sections.open_amount(section));
                    brush.label_left(
                        title,
                        Style::new(12, 400),
                        heading.content(),
                        brush.theme.text2,
                    );
                }
                Row::Place(place) => places::paint(
                    brush,
                    rect,
                    place,
                    selection(&place.path),
                    State {
                        focus: focused && input.sidebar_action,
                        ..State::default()
                    },
                    (strength, tint(places::empty_button(rect))),
                ),
                Row::Network => paint_browse(brush, rect, browsing, strength),
                Row::Bookmark(place) => {
                    self.edits
                        .paint_row(brush, rect, place, selection(&place.path), strength)
                }
                Row::Drive(drive) if network::is_share(drive) => {
                    self.paint_share(
                        brush,
                        rect,
                        drive,
                        (active.unwrap_or(current), browsing),
                        strength,
                    );
                }
                Row::Drive(drive) => devices::paint(
                    &self.devices,
                    brush,
                    rect,
                    drive,
                    (&self.spaces, self.browsing),
                    (
                        devices::root(drive, &self.spaces).map_or(0.0, |root| selection(root)),
                        tint,
                    ),
                ),
            }
            if focused && !input.sidebar_action {
                self.sections.paint_focus(brush, rect);
            }
        }
        brush.painter.set_clip(viewport);
        self.paint_ghost(brush, area);
        brush.separator(Rect::new(area.right() - 1, area.y, 1, area.height));
        brush.painter.set_clip(clip);
    }

    fn paint_share(
        &self,
        brush: &mut Brush,
        rect: Rect,
        drive: &super::Drive,
        (active, browsing): (&Path, bool),
        tint: f32,
    ) {
        let selected = !browsing && drive.points.iter().any(|point| point == active);
        let amount = if browsing {
            0.
        } else {
            drive
                .points
                .iter()
                .map(|p| self.selection.amount(p, active))
                .fold(0., f32::max)
        };
        Sections::paint_checked_link(
            brush,
            rect,
            IconKind::Folder,
            self.share(drive),
            selected,
            (amount, tint),
        );
    }
}

fn paint_browse(brush: &mut Brush, rect: Rect, selected: bool, tint: f32) {
    let label = "Browse Network";
    let name = if brush.text.measure(label, Style::new(13, 400)) > Sections::label_area(rect).width
    {
        "Browse"
    } else {
        label
    };
    Sections::paint_icon_link(
        brush,
        rect,
        IconKind::Ethernet,
        name,
        State {
            selected,
            ..State::default()
        },
        (0, tint),
    );
}
