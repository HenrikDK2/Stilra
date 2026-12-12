use stilra_app::{
    ui::{Brush, Damage, Rect, Text, Theme, Widgets},
    wl::Error,
};

use stilra_sys::time::monotonic_ns;

use super::{
    App,
    flash::{Flash, TargetHit},
    input::paint_header,
    layout::Layout,
    ops_ui::{self, Layer, Operations},
    picker::{self, Picker},
    window::Window,
};

mod footer;

pub(super) use footer::DEVICE_FOOTER_TEXT;
use footer::paint_status;

pub(super) enum ScrollPaint {
    Redraw,
    Copy { pending: bool },
}

impl ScrollPaint {
    pub fn from_env() -> Self {
        if stilra_sys::test_var!("WM_FILES_SCROLL").is_some_and(|mode| mode == "redraw") {
            Self::Redraw
        } else {
            Self::Copy { pending: false }
        }
    }

    fn copying(&self, drop: Option<Rect>) -> bool {
        drop.is_none() && matches!(self, Self::Copy { .. })
    }
}

impl App {
    pub fn paint(&mut self) -> Result<Option<usize>, Error> {
        if !self.can_paint() {
            return Ok(None);
        }

        let start = monotonic_ns();
        let header = self.header_paint_state(start);
        let view_tints = self.view_pointer_tints(start);

        let pointer_sample = self.pathbar_sample(start);
        let picker_tint = self.picker_pointer_tint(start);
        let sidebar_tint = self.sidebar_pointer_tint(pointer_sample);
        let (operation_tint, flash_tint) = self.dialog_pointer_tints(start);
        let dates = super::list::Dates::new(self.update_list_date(), &self.zone);
        let theme = &self.settings.look.theme;
        let current = self.navigation.history.path();
        let (layout, grid, thumbs) = (self.layout, self.settings.grid, &self.thumbnails);
        let count = self.list.entries.visible().len();
        let query = self.filter.query.as_ref();

        let background = Brush::solid_window_color(theme, self.settings.translucent);
        let drop_highlight = self.drop_highlight();
        let body_drop = drop_highlight.filter(|area| !layout.path.contains(area.x, area.y));
        let marquee = self.marquee_rect();
        let picker_enabled = self.picker_enabled();
        let retained_rows = self.retained_rows_available();
        let cursor = if self.input.keyboard_active
            && self.input.keyboard_navigation
            && !self.input.sidebar_focused
            && self.pathbar.edit.is_none()
            && self.filter.query.is_none()
        {
            self.list.cursor
        } else {
            None
        };
        let (item_animation, renaming) = self.list.item_state(start, self.renaming());
        let view_toggle = &mut self.view_toggle;
        let window = &mut self.window;
        let (list, sidebar, pathbar, text) =
            (&self.list, &self.sidebar, &self.pathbar, &mut self.text);
        let cut = self.ops.cut_names(current);
        let row_labels = (self.status.as_str(), query.map(|edit| edit.value()));
        let view = super::viewport::View {
            layout,
            list,
            theme,
            background,
            dates,
            cursor,
            settled: retained_rows
                && item_animation.is_none()
                && cut.is_none()
                && marquee.is_none()
                && drop_highlight.is_none(),
        };

        let viewport = window.prepare_list_paint(
            view,
            text,
            &mut self.damage,
            self.scroll_paint.copying(drop_highlight.or(marquee)),
        )?;

        let (ops, flash) = (&self.ops, &self.flash);
        let tints = (&operation_tint, &flash_tint, &picker_tint);
        let modals = (ops, flash, self.picker.as_ref());
        let glass = (layout, &mut *text, theme, &mut self.damage);
        let (separate_dialog, overlay_layer) = paint_glass(window, glass, modals, tints)?;

        let result = window.target.paint_frosted_widgets(
            (window.role.surface(), self.view_size),
            (&window.shell.shm, &window.shell.queue),
            (
                &mut self.damage,
                Widgets::new(text, theme, &mut window.shapes),
            ),
            (&window.frost, &mut window.frost_region),
            |brush| {
                let clip = brush.painter.clip();
                brush.window_background(layout.full, self.settings.translucent);

                if layout.header.intersects(clip) {
                    paint_header(brush, layout, header, view_tints, view_toggle, start);
                    let path = (layout.path, query, self.input.keyboard_active);
                    pathbar.paint(brush, path, (pointer_sample, drop_highlight));
                }

                sidebar.paint(brush, layout.sidebar, current, &self.input, &sidebar_tint);

                if !grid.active {
                    list.paint_columns(brush, layout, (self.settings.sort, &self.input));
                }

                if !viewport {
                    if grid.active && count != 0 {
                        grid.paint(
                            brush, layout, list, thumbs, (item_animation, renaming, cursor),
                        );
                    } else {
                        let tiles = (&thumbs.tiles, item_animation, cursor);
                        list.paint_rows(brush, layout, row_labels, dates, tiles);
                    }

                    if let Some(names) = cut {
                        list.paint_cut(brush, layout, names, background);
                    }
                }

                if let Some(picker) = &mut self.picker {
                    picker.paint(brush, layout, picker_enabled, &picker_tint);
                } else if layout.footer.intersects(clip) && !self.sidebar.browsing {
                    let state = (row_labels.0, query.is_some(), grid.active);
                    paint_status(brush, layout, &list.entries, sidebar, current, state);
                }

                paint_list_feedback(brush, body_drop, marquee);

                ops.paint(brush, layout, list.scroll, separate_dialog, &operation_tint);
                let modals = (ops, flash, self.picker.as_ref());
                paint_modals(brush, (layout, overlay_layer), modals, tints);

                super::viewer::paint(self.viewer.as_ref(), brush, layout.full);
            },
        )?;

        Ok(result.map(|slots| {
            self.painted(start, count);

            if viewport { slots.max(2) } else { slots }
        }))
    }

    fn can_paint(&mut self) -> bool {
        use super::window::FirstFrame;

        if self.window.first_frame == FirstFrame::Unconfigured
            || !self.started
            || !self.window.target.ready()
        {
            return false;
        }

        let now = monotonic_ns();
        self.advance_sidebar(now);
        self.scroll_tick(now);

        if self.view_toggle.needs_frame() {
            self.damage.add(self.layout.view_toggle());
        }

        if self.input.header_feedback.needs_frame {
            self.damage.add(self.layout.header);
        }

        if self.input.header_feedback.overlay_needs_frame || self.ops.overlay_easing(now) {
            self.damage.add(self.overlay_damage());
        }

        if self.input.header_feedback.sidebar_needs_frame {
            self.damage.add(self.layout.sidebar);
        }

        if self.pathbar.needs_frame {
            self.damage.add(self.layout.path);
        }

        self.settle_expansion(now);
        self.damage_size_fades(now);

        if let Some((index, id, click)) = self.list.click
            && click.released()
        {
            let view = self.layout.list;
            let area = view.cell(index, self.list.scroll).intersection(view.area());

            if self.list.entries.visible().get(index) == Some(&id) && !area.is_empty() {
                self.damage.add(area);

                if click.finished(now) {
                    self.list.click = None;
                }
            } else {
                self.list.click = None;
            }
        }

        !self.damage.is_empty() || matches!(self.scroll_paint, ScrollPaint::Copy { pending: true })
    }

    /// Main-surface damage for an eased modal frame. Cards on the glass layer repaint
    /// there, and the glass layer is a synchronized child: the main surface only has to
    /// commit to present it, so one pixel of unchanged scrim stands in for a full repaint.
    /// The picker's footer and the extract folder buttons sit on the main surface.
    fn overlay_damage(&self) -> Rect {
        let full = self.layout.full;

        if self.window.overlay_layer == Layer::Scrim
            && self.picker.is_none()
            && !self.ops.picking_extract_folder()
        {
            Rect::new(full.x, full.y, 1, 1)
        } else {
            full
        }
    }

    fn pathbar_sample(&mut self, now: u64) -> u64 {
        let animated = self.settings.animations == super::theme::Animations::On;
        self.pathbar.needs_frame = animated && self.pathbar.moving(now);

        if animated { now } else { u64::MAX }
    }

    fn retained_rows_available(&self) -> bool {
        !self.settings.grid.active
            && !(self.settings.translucent && self.settings.look.theme.frost)
            && !self.thumbnails.tiles.has_tiles()
            && self.navigation.metadata.is_none()
            && !self.navigation.inflight_metadata
            && self.list.size_fades.is_empty()
            && !self.ops.overlays_list()
            && !self.flash.open()
            && !self.viewer_open()
    }

    fn painted(&mut self, start: u64, count: usize) {
        use super::window::FirstFrame;

        if let ScrollPaint::Copy { pending } = &mut self.scroll_paint {
            *pending = false;
        }

        let now = monotonic_ns();
        self.window.first_frame = self.window.first_frame.max(FirstFrame::Submitted);
        self.window.awaiting_frame = true;

        if self.pending_changes != 0 {
            let count = std::mem::take(&mut self.pending_changes);
            self.trace.emit(format_args!("files-update n={count}"));
        }

        if let Some(listing) = self.pending_list_trace.take() {
            self.trace.emit(format_args!(
                "files-listed n={count} ns={} path={:?}",
                now - listing,
                self.current(),
            ));
        }

        self.trace.emit(format_args!(
            "files-frame n={count} scroll={} size={}x{} ns={}",
            self.list.scroll,
            self.view_size.width,
            self.view_size.height,
            now - start
        ));
    }
}

fn paint_list_feedback(brush: &mut Brush, drop: Option<Rect>, marquee: Option<Rect>) {
    if let Some(area) = drop {
        stilra_app::ui::widgets::drop_highlight(brush, area);
    }

    if let Some(area) = marquee {
        stilra_app::ui::widgets::selection_marquee(brush, area);
    }
}

/// Modals outside the operation sheet: Extract to folder, Compress, Flash to
/// drive and the picker's Replace prompt.
type Modals<'a> = (&'a Operations, &'a Flash, Option<&'a Picker>);
type Tints<'a, O, D, C> = (&'a O, &'a D, &'a C);

fn paint_modals<O, D, C>(
    brush: &mut Brush,
    (layout, layer): (Layout, Layer),
    (ops, flash, picker): Modals<'_>,
    (operation, drive, chooser): Tints<'_, O, D, C>,
) where
    O: Fn(ops_ui::Target) -> f32,
    D: Fn(TargetHit) -> f32,
    C: Fn(picker::Target) -> f32,
{
    ops.paint_overlay(brush, layout, layer, operation);
    flash.paint(brush, layout, layer, drive);

    if let Some(picker) = picker {
        picker.paint_modal(brush, layout.full, layer, chooser);
    }
}

/// Paint the operation sheet, else the open modals' cards, on the glass layer.
fn paint_glass<O, D, C>(
    window: &mut Window,
    (layout, text, theme, damage): (Layout, &mut Text, &Theme, &mut Damage),
    modals: Modals<'_>,
    tints: Tints<'_, O, D, C>,
) -> Result<(bool, Layer), Error>
where
    O: Fn(ops_ui::Target) -> f32,
    D: Fn(TargetHit) -> f32,
    C: Fn(picker::Target) -> f32,
{
    let (ops, flash, picker) = modals;
    let open = ops.overlay() || flash.open() || picker.is_some_and(Picker::modal);
    let draw = |brush: &mut Brush| paint_modals(brush, (layout, Layer::Card), modals, tints);
    let draw: Option<&dyn Fn(&mut Brush)> = open.then_some(&draw);

    let before = window.overlay_layer;
    let painted = window.paint_confirmations(ops, layout, (text, theme), (tints.0, draw))?;

    // A card that fell back to the main surface (no free glass buffer) after a
    // one-pixel commit frame needs the whole surface again.
    if before == Layer::Scrim && painted.1 != Layer::Scrim {
        damage.add(layout.full);
    }

    Ok(painted)
}
