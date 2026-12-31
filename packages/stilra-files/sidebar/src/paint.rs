use super::{Rect, Row, Sections, Sidebar, devices, layout, network, places};
use std::path::Path;
use stilra_app::ui::{
    Brush, IconKind, Rgba, Theme, interact::State, text::Style, widgets::TreeRow,
};

// Scope the quieter defaults to navigation. Keep custom text palettes intact.
fn sidebar_theme(theme: &Theme) -> Theme {
    let defaults = Theme::default();
    let mut sidebar = theme.clone();
    if (theme.text1, theme.text2, theme.text3) == (defaults.text1, defaults.text2, defaults.text3) {
        sidebar.text1 = Rgba::opaque(0xd2, 0xd7, 0xe0);
        sidebar.text3 = Rgba::opaque(0x9c, 0xa3, 0xb1);
    }
    sidebar
}

fn paint_heading(
    brush: &mut Brush,
    area: Rect,
    frame: Rect,
    title: &str,
    open: f32,
    strength: f32,
) {
    Sections::paint_highlight(brush, frame, false, strength);
    let heading = TreeRow::new(Rect::new(area.x, frame.y, area.width, frame.height));
    heading.disclosure(brush, open);

    let content = heading.content();
    let style = Style::new(14, 600);
    brush.label_left(title, style, content, brush.theme.text1);
    let left = content.x + brush.text.measure(title, style) + 12;
    let width = frame.right() - left;
    if width >= 12 {
        brush.separator(Rect::new(left, frame.center().1, width, 1));
    }
}

#[derive(Clone, Copy)]
pub struct PaintState {
    pub focused_cursor: Option<usize>,
    pub sidebar_action: bool,
    pub browsing_network: bool,
    pub network_active: bool,
}

impl Sidebar {
    pub fn paint(
        &self,
        brush: &mut Brush,
        area: Rect,
        current: &Path,
        state: PaintState,
        tint: &impl Fn(Rect) -> f32,
    ) {
        let clip = brush.painter.clip();
        if !area.intersects(clip) {
            return;
        }
        let theme = sidebar_theme(brush.theme);
        let brush = &mut brush.painter.widgets(brush.text, &theme);
        let viewport = area.intersection(clip);
        let browsing = state.browsing_network;
        let focused_index = (!browsing).then_some(state.focused_cursor).flatten();
        let mut index = 0;
        let mut bookmark = 0;
        let active = self.active_share(current);
        let share_state = (active.unwrap_or(current), browsing);
        let selection = |path: &Path| {
            if browsing || active.is_some() {
                0.
            } else {
                self.selection.amount(path, current)
            }
        };

        for (bounds, visible, row) in self.layout(area).1 {
            let full = bounds == visible;
            let focused = full && focused_index == Some(index);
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
                // Keep the focus tick and hover edge clear of the disclosure.
                Rect::from_edges(area.x + 4, bounds.y, bounds.right(), bounds.bottom())
            } else {
                layout::child(bounds)
            };
            match row {
                Row::Section(section, title) => paint_heading(
                    brush,
                    area,
                    rect,
                    title,
                    self.sections.open_amount(section),
                    strength,
                ),
                Row::Place(place) => places::paint(
                    brush,
                    rect,
                    place,
                    selection(&place.path),
                    State {
                        focus: focused && state.sidebar_action,
                        ..State::default()
                    },
                    (strength, tint(places::empty_button(rect))),
                ),
                Row::Network => {
                    paint_network_action(brush, rect, state.network_active, strength);
                }
                Row::Bookmark(place) => {
                    self.edits
                        .paint_row(brush, rect, place, selection(&place.path), strength)
                }
                Row::Drive(drive) if !network::is_share(drive) => devices::paint(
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
                Row::Local(_) | Row::Saved(_) | Row::Drive(_) => {
                    self.paint_share(brush, rect, row, share_state, strength);
                }
            }

            if focused && !state.sidebar_action {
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
        row: Row<'_>,
        (active, browsing): (&Path, bool),
        strength: f32,
    ) {
        let connected;
        let compact = rect.width < 160;
        let (labels, points) = match row {
            Row::Local(share) => (
                (
                    share.name.as_str(),
                    Some(if compact { "Local" } else { "This computer" }),
                ),
                std::slice::from_ref(&share.path),
            ),
            Row::Saved(saved) => (
                (
                    saved.entry.name.as_str(),
                    Some(if compact {
                        saved
                            .detail
                            .strip_prefix("Saved · ")
                            .unwrap_or(&saved.detail)
                    } else {
                        &saved.detail
                    }),
                ),
                [].as_slice(),
            ),
            Row::Drive(drive) => {
                let (name, host) = network::share(drive);
                connected = network::connection_label(host, compact);
                ((name, Some(&*connected)), drive.points.as_slice())
            }
            _ => return,
        };
        let selected = !browsing && points.iter().any(|point| point == active);
        let amount = if browsing {
            0.
        } else {
            points
                .iter()
                .map(|p| self.selection.amount(p, active))
                .fold(0., f32::max)
        };
        Sections::paint_checked_link(
            brush,
            rect,
            IconKind::Folder,
            labels,
            selected,
            (amount, strength),
        );
    }
}

fn paint_network_action(brush: &mut Brush, rect: Rect, selected: bool, tint: f32) {
    let label = "Connect to server";
    let name = if brush.text.measure(label, Style::new(13, 400)) > Sections::label_area(rect).width
    {
        "Connect"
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_preserves_configured_text_and_non_text_tokens() {
        let defaults = Theme::default();
        let sidebar = sidebar_theme(&defaults);
        assert_ne!(sidebar.text1, defaults.text1);
        assert_ne!(sidebar.text3, defaults.text3);
        assert_eq!(
            Theme {
                text1: defaults.text1,
                text3: defaults.text3,
                ..sidebar
            },
            defaults
        );
        let custom = Theme {
            text1: Rgba::opaque(10, 20, 30),
            ..defaults
        };
        assert_eq!(sidebar_theme(&custom), custom);
    }
}
