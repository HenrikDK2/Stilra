use stilra_ui::{
    Look, Painter, Rect, Rgba, Scale, Shapes, Text, TextEdit, interact::State, text::Style,
    widgets::Button,
};

use stilra_wlclient::{SurfaceDamage, still::Still};

use super::{
    Mode, Selection, Size, Tool, Topology,
    annotations::Point,
    extent,
    input::context_menu,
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
    pub focus: Option<usize>,
    pub context: Option<(u32, Point)>,
    pub picker: Option<&'a FolderPicker>,
    pub typing: Option<&'a TextEdit>,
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
                Mode::Window => pointer
                    .and_then(|point| self.topology.window(name, point).map(|window| window.area)),
            }
        });

        if let Some(frame) = self.frames.get(name) {
            blit(
                pixels,
                size,
                extent(size),
                frame,
                &frame.pixels,
                extent(size),
            );
            let visible = candidate
                .unwrap_or_default()
                .scaled(scale)
                .intersection(extent(size));
            shade(pixels, size, visible);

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

        Toolbar::new(bounds, crop.filter(|_| confirmed)).paint(
            &mut brush,
            toolbar::Style {
                mode: self.mode,
                tool: self.tool,
                color: self.color,
                width: self.width,
                pointer,
                focus: self.focus.filter(|_| pointer.is_some()),
                history: selection.map_or((false, false), |selection| selection.marks.available()),
                selected_tool: selection.and_then(|s| s.marks.selected().map(|(_, tool)| tool)),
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
        if let Some((_, point)) = self.context.filter(|(output, _)| *output == id) {
            let menu = context_menu(bounds, point);
            Button::new(menu, "Save As…").paint(
                brush,
                State {
                    hover: pointer.is_some_and(|(x, y)| menu.contains(x, y)),
                    ..State::default()
                },
            );
        }

        if let Some(typing) = self.typing.filter(|_| selected) {
            let area = Rect::new(
                (bounds.width - 360).max(0) / 2,
                48,
                bounds.width.min(360),
                38,
            );
            brush.popover(area, 8, true);
            let value = typing.value();
            brush.label_left(
                if value.is_empty() {
                    "Type annotation, then press Enter"
                } else {
                    value
                },
                Style::new(14, 550),
                area.inset(8),
                brush.theme.text1,
            );
        }

        if let Some(picker) = self.picker.filter(|_| selected) {
            picker.paint(brush, bounds, pointer, "Save screenshot", "Save here");
        }

        if let Some(notice) = self.notice.filter(|_| selected) {
            let width = bounds.width.min(430);
            let area = Rect::new((bounds.width - width) / 2, 48, width, 28);
            brush.popover(area, 7, true);
            brush.label(notice, Style::new(13, 600), area, brush.theme.text1);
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
    brush.popover(rect, 5, true);
    brush.label(&label, Style::mono(12), rect, brush.theme.text1);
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

fn blit(pixels: &mut [u32], size: Size, dest: Rect, source: &Still, data: &[u32], clip: Rect) {
    let area = dest.intersection(clip).intersection(extent(size));
    let stride = size.width as usize;
    let source_width = source.size.width as usize;

    if area == dest
        && area.width == source.size.width as i32
        && area.height == source.size.height as i32
    {
        for y in 0..area.height as usize {
            let offset = (area.y as usize + y) * stride + area.x as usize;
            pixels[offset..offset + source_width]
                .copy_from_slice(&data[y * source_width..(y + 1) * source_width]);
        }

        return;
    }

    for y in area.y..area.bottom() {
        let source_y = (y - dest.y) as usize * source.size.height as usize / dest.height as usize;

        for x in area.x..area.right() {
            let source_x = (x - dest.x) as usize * source_width / dest.width as usize;
            pixels[y as usize * stride + x as usize] = data[source_y * source_width + source_x];
        }
    }
}

fn shade(pixels: &mut [u32], size: Size, visible: Rect) {
    let stride = size.width as usize;

    for (y, row) in pixels.chunks_exact_mut(stride).enumerate() {
        if (visible.y..visible.bottom()).contains(&(y as i32)) {
            dim(&mut row[..visible.x as usize]);
            dim(&mut row[visible.right() as usize..]);
        } else {
            dim(row);
        }
    }
}

fn dim(pixels: &mut [u32]) {
    for pixel in pixels {
        *pixel = 0xff00_0000 | (*pixel >> 1 & 0x007f_7f7f);
    }
}
