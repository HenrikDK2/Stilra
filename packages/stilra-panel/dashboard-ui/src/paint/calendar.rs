use crate::calendar::{Calendar, Geometry, Target};
use panel_dashboard::TextStyle as Style;
use stilra_ui::{Painter, Rect};

use stilra_raster::IconKind;
use stilra_ui::{
    interact::State,
    widgets::{Button, CalendarDay, Kind},
};

/// Calendar popup body: big time, date, month title with navigation, month grid.
pub fn calendar_popup<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    calendar: &Calendar,
    (glass, body): (Rect, Rect),
    sample: u64,
) {
    if glass.is_empty() {
        return;
    }

    let theme = content.theme;
    let geometry = Geometry {
        body,
        week_numbers: calendar.week_numbers,
    };

    painter.widgets(content.text, theme).shadowed_panel_glass(
        glass,
        panel_dashboard::drawer::POPOVER_RADIUS,
        panel_dashboard::drawer::POPOVER_SHADOW,
        theme.panel_popover(),
    );
    // A 4 px inset fits inside the 12 px arcs, even as the reveal shrinks.
    painter.set_clip(
        painter
            .clip()
            .intersection(glass.inset(panel_dashboard::drawer::POPOVER_RADIUS / 3)),
    );

    calendar_time(painter, content, &geometry);
    let theme = content.theme;

    painter.widgets(content.text, theme).label_left(
        &content.clock.full_date,
        Style::Row,
        geometry.date(),
        content.theme.text2,
    );
    calendar_navigation(painter, content, calendar, &geometry, sample);
    calendar_grid(painter, content, calendar, &geometry, sample);
}

fn calendar_time<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    geometry: &Geometry,
) {
    let theme = content.theme;
    let clock = &content.clock;

    let hour = crate::clock_hour(clock, content.clock12);
    let time = geometry.time();

    for (offset, text, color) in [
        (0, hour, theme.text1),
        (42, ":", theme.accent_text),
        (84, clock.minute.as_str(), theme.text1),
    ] {
        let digits = Rect::new(time.x + offset, time.y, 64, time.height);

        painter
            .widgets(content.text, theme)
            .label(text, Style::DrawerTime, digits, color);
    }
}

/// Month title, the Today pill (only away from the current month) and prev/next.
fn calendar_navigation<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    calendar: &Calendar,
    geometry: &Geometry,
    sample: u64,
) {
    let theme = content.theme;

    let shown = calendar.month.shown();
    let mut title = stilra_os_api::StackBuf::<32>::new();
    title.fmt(format_args!("{} {}", shown.month_name(), shown.year));
    painter.widgets(content.text, theme).label_left(
        &title,
        Style::Title,
        geometry.title(),
        theme.text1,
    );

    if calendar.month.away() {
        let focus = calendar.focus == Some(Target::Today);
        let tint = calendar.pointer.amount(Target::Today, sample);

        Button::new(geometry.today(), "Today")
            .kind(Kind::Plain)
            .radius(14)
            .fill(theme.soft)
            .ink_color(theme.accent_text)
            .pointer_tint(tint)
            .focus_amount(f32::from(focus))
            .paint(&mut painter.widgets(content.text, theme), State::default());
    }

    for (id, target, rect, icon) in [
        (
            300,
            Target::Previous,
            geometry.previous(),
            IconKind::ChevronLeft,
        ),
        (301, Target::Next, geometry.next(), IconKind::ChevronRight),
    ] {
        Button::glyph(rect, icon, id, 14)
            .pointer_tint(calendar.pointer.amount(target, sample))
            .paint(
                &mut painter.widgets(content.text, theme),
                State {
                    focus: calendar.focus == Some(target),
                    ..State::default()
                },
            );
    }
}

fn calendar_grid<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    calendar: &Calendar,
    geometry: &Geometry,
    sample: u64,
) {
    let theme = content.theme;
    let shown = calendar.month.shown();

    for (column, name) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
        .into_iter()
        .enumerate()
    {
        painter.widgets(content.text, theme).label(
            name,
            Style::Caption,
            geometry.column(column),
            theme.text3,
        );
    }

    for (row, week) in shown.month_grid().iter().enumerate() {
        if geometry.week_numbers {
            let number = week[0].iso_week().1;
            let digits = [b'0' + number / 10, b'0' + number % 10];

            painter.widgets(content.text, theme).label(
                std::str::from_utf8(&digits).unwrap_or_default(),
                Style::Caption,
                geometry.week_number(row),
                theme.text3,
            );
        }

        for (column, day) in week.iter().enumerate() {
            let digits = [b'0' + day.day / 10, b'0' + day.day % 10];
            let text =
                std::str::from_utf8(&digits[usize::from(day.day < 10)..]).unwrap_or_default();
            let state = State {
                selected: calendar.month.selected == Some(*day),
                focus: calendar.focus == Some(Target::Day(row, column)),
                ..State::default()
            };

            CalendarDay::new(geometry.cell(row, column), text)
                .today(*day == calendar.month.today)
                .outside_month(day.month != shown.month)
                .paint_feedback(
                    &mut painter.widgets(content.text, theme),
                    state,
                    Some(calendar.pointer.amount(Target::Day(row, column), sample)),
                );
        }
    }
}
