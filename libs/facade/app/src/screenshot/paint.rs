use stilra_ui::{
    Look, Painter, Rect, Rgba, Scale, Shapes, Text, TextEdit,
    text::Style,
    widgets::{Badge, Menu},
};

use stilra_wlclient::{SurfaceDamage, still::Still};

use super::{
    Mode, Selection, Size, Tool, Topology,
    annotations::Point,
    extent,
    input::SAVE_AS,
    raster::{blit, copy_shaded, shade},
    selection::{logical_rect, pixel_rect},
    toolbar::{self, Toolbar},
};

use crate::folder_picker::FolderPicker;

pub(super) struct Model<'a> {
    pub frames: &'a std::collections::BTreeMap<String, Still>,
    pub topology: &'a Topology,
    pub mode: Mode,
    pub tool: Tool,
    pub color: Rgba,
    pub width: i32,
    pub selection: Option<&'a Selection>,
    pub pointer: Option<(u32, Point)>,
    pub target: Option<(u32, Point)>,
    pub controls: toolbar::Controls,
    pub folder: &'a str,
    pub can_capture: bool,
    pub choosing_destination: bool,
    pub focus: Option<usize>,
    pub context: Option<(u32, Rect)>,
    pub picker: Option<&'a FolderPicker>,
    pub typing: Option<&'a TextEdit>,
    pub typing_focused: bool,
    pub notice: Option<&'a str>,
}

pub(super) fn damage(previous: &[u32], next: &[u32], size: Size) -> SurfaceDamage {
    if previous.len() != next.len() {
        return SurfaceDamage::Full;
    }

    let rows = previous
        .chunks_exact(size.width as usize)
        .zip(next.chunks_exact(size.width as usize));
    let mut dirty = Rect::default();

    for (y, (before, after)) in rows.enumerate() {
        if before == after {
            continue;
        }

        let mut changed = before.iter().zip(after);
        let first = changed
            .clone()
            .position(|(a, b)| a != b)
            .expect("different row");
        let last = changed.rposition(|(a, b)| a != b).expect("different row");
        dirty = dirty.union(Rect::new(
            first as i32,
            y as i32,
            (last - first + 1) as i32,
            1,
        ));
    }

    if dirty.is_empty() {
        SurfaceDamage::None
    } else {
        SurfaceDamage::Buffer {
            x: dirty.x,
            y: dirty.y,
            width: dirty.width,
            height: dirty.height,
        }
    }
}

impl Model<'_> {
    #[expect(
        clippy::too_many_arguments,
        reason = "paint receives one view and its drawing resources"
    )]
    pub fn draw(
        &self,
        id: u32,
        name: &str,
        bounds: Rect,
        pixels: &mut [u32],
        size: Size,
        scale: Scale,
        shapes: &mut Shapes,
        text: &mut Text,
        look: &Look,
    ) {
        let selection = self.selection.filter(|selection| selection.output == id);
        let crop = selection.and_then(|selection| selection.crop.rect());
        let pointer = self
            .pointer
            .filter(|(output, _)| *output == id)
            .map(|(_, p)| p);
        let candidate = crop.or_else(|| {
            if self.selection.is_some() {
                return None;
            }

            match self.mode {
                Mode::Region => None,
                Mode::Output => pointer.map(|_| bounds),
                Mode::Window => self
                    .target
                    .filter(|(output, _)| *output == id)
                    .map(|(_, point)| point)
                    .and_then(|point| self.topology.window(name, point).map(|window| window.area)),
            }
        });

        if let Some(frame) = self.frames.get(name) {
            let visible = candidate
                .unwrap_or_default()
                .scaled(scale)
                .intersection(extent(size));

            if frame.size == size {
                copy_shaded(pixels, &frame.pixels, size, visible);
            } else {
                blit(
                    pixels,
                    size,
                    extent(size),
                    frame,
                    &frame.pixels,
                    extent(size),
                );
                shade(pixels, size, visible);
            }

            if let (Some(selection), Some(crop)) = (selection, crop) {
                let (area, source) = selection.source(bounds, frame);

                if selection.window.is_some() || !selection.marks.is_empty() {
                    let mut rendered = source.pixels.clone();
                    selection
                        .marks
                        .render(&mut rendered, extent(source.size), text);
                    blit(
                        pixels,
                        size,
                        area.scaled(scale),
                        source,
                        &rendered,
                        crop.scaled(scale),
                    );
                }
            }
        } else {
            pixels.fill(0xff12_1212);
        }

        let mut canvas = Painter::new(pixels, (bounds.width, bounds.height), scale, shapes);
        let mut brush = canvas.widgets(text, &look.theme);
        let confirmed = selection.is_some_and(|selection| selection.confirmed);

        if let Some(area) = candidate.filter(|rect| !rect.is_empty()) {
            brush.painter.ring(area, 0, 2, look.theme.accent);

            if confirmed {
                handles(&mut brush, area);
            }

            if let Some(frame) = self.frames.get(name) {
                let (source_area, source) =
                    selection.map_or((bounds, frame), |s| s.source(bounds, frame));
                let rect = pixel_rect(area, source_area, source);
                let connector = (self.mode == Mode::Output).then_some(name);
                readout(&mut brush, bounds, area, rect, connector);

                if let Some((outline, _)) = selection.and_then(|s| s.marks.selected()) {
                    let outline = logical_rect(outline, source_area, source).intersection(area);
                    brush.painter.ring(outline, 0, 1, look.theme.accent);
                }
            }
        }

        let mut controls = self.controls;

        if selection.is_none() {
            controls.stage = toolbar::Stage::Selection;
        }

        let selected_tool = selection.and_then(|s| s.marks.selected().map(|(_, tool)| tool));
        Toolbar::new(bounds, controls, selected_tool.unwrap_or(self.tool)).paint(
            &mut brush,
            toolbar::Style {
                mode: self.mode,
                tool: self.tool,
                color: self.color,
                width: self.width,
                pointer,
                focus: self.focus.filter(|_| pointer.is_some()),
                history: selection.map_or((false, false), |selection| selection.marks.available()),
                controls,
                can_capture: self.can_capture,
                folder: self.folder,
            },
        );

        self.draw_dialogs(&mut brush, bounds, id, pointer, selection.is_some());
    }

    fn draw_dialogs(
        &self,
        brush: &mut stilra_ui::Brush<'_, '_>,
        bounds: Rect,
        id: u32,
        pointer: Option<Point>,
        selected: bool,
    ) {
        if let Some((_, menu)) = self.context.filter(|(output, _)| *output == id) {
            let mut view = Menu::default();
            view.hover_popup(menu, pointer, 1, |_| SAVE_AS);
            view.paint_popup(brush, menu, None, 1, |_| SAVE_AS);
        }

        if let Some(typing) = self.typing.filter(|_| selected) {
            let area = Rect::new(
                (bounds.width - 360).max(0) / 2,
                48,
                bounds.width.min(360),
                38,
            );
            stilra_ui::widgets::TextField::new(area)
                .rounded(8, 8)
                .style(Style::new(14, 550))
                .placeholder("Type annotation, then press Enter")
                .paint(brush, typing, self.typing_focused);
        }

        if let Some(picker) = self
            .picker
            .filter(|_| selected || self.choosing_destination)
        {
            let (title, action) = if self.choosing_destination {
                ("Save location", "Use folder")
            } else {
                ("Save screenshot", "Save here")
            };
            picker.paint(brush, bounds, pointer, title, action);
        }

        if let Some(notice) = self.notice {
            let width = bounds.width.min(430);
            let area = Rect::new((bounds.width - width) / 2, 48, width, 28);
            Badge::new(area, notice)
                .glass()
                .radius(7)
                .style(Style::new(13, 600))
                .paint(brush);
        }
    }
}

fn readout(
    brush: &mut stilra_ui::Brush<'_, '_>,
    bounds: Rect,
    area: Rect,
    pixels: Rect,
    connector: Option<&str>,
) {
    let dimensions = format!("{} × {}", pixels.width, pixels.height);

    let (label, width) = match connector {
        Some(name) => (format!("{name} · {dimensions}"), 174),
        None => (dimensions, 110),
    };

    let rect = Rect::new(
        area.x.clamp(0, (bounds.width - width).max(0)),
        (area.y - 27).max(48).min((bounds.height - 24).max(0)),
        width.min(bounds.width),
        24,
    );
    Badge::new(rect, &label)
        .glass()
        .radius(5)
        .style(Style::mono(12))
        .paint(brush);
}

fn handles(brush: &mut stilra_ui::Brush<'_, '_>, rect: Rect) {
    let (middle_x, middle_y) = rect.center();
    let accent = brush.theme.accent;

    for (x, y) in [
        (rect.x, rect.y),
        (middle_x, rect.y),
        (rect.right(), rect.y),
        (rect.x, middle_y),
        (rect.right(), middle_y),
        (rect.x, rect.bottom()),
        (middle_x, rect.bottom()),
        (rect.right(), rect.bottom()),
    ] {
        let handle = Rect::new(x - 4, y - 4, 8, 8);
        brush.painter.fill(handle, 2, accent);
        brush.painter.ring(handle, 2, 1, Rgba::BLACK);
    }
}
