use stilra_config::Look;
use stilra_ui::{
    Painter, Rect, Rgba, Scale, Shapes, Text, TextEdit,
    text::Style,
    widgets::{Badge, CropFrame, Menu},
};

use stilra_wlclient::{SurfaceDamage, still::Still};

use super::{
    Mode, Selection, Size, Tool, Topology,
    annotations::Point,
    extent,
    input::{Hit, SAVE_AS},
    raster::{blit, copy_shaded, shade},
    selection::{logical_rect, pixel_rect},
    toolbar::{self, Toolbar},
};

pub(super) struct Model<'a> {
    pub frames: &'a std::collections::BTreeMap<String, std::sync::Arc<Still>>,
    pub topology: &'a Topology,
    pub mode: Mode,
    pub tool: Tool,
    pub color: Rgba,
    pub width: i32,
    pub selection: Option<&'a Selection>,
    pub pointer: Option<(u32, Point)>,
    pub feedback: &'a stilra_ui::interact::PointerFeedback<(u32, Hit)>,
    pub now: u64,
    pub target: Option<(u32, Point)>,
    pub controls: toolbar::Controls,
    pub mode_widths: [i32; 3],
    pub folder: &'a str,
    pub focus: Option<usize>,
    pub focused_output: Option<u32>,
    pub context: Option<(u32, Rect)>,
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
        scratch: &mut Vec<u32>,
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
        let candidate = crop.or_else(|| self.hover_candidate(id, name, bounds, pointer));

        if let Some(frame) = self.frames.get(name) {
            let visible = candidate
                .unwrap_or_default()
                .scaled(scale)
                .intersection(extent(size));

            let direct = selection.filter(|selection| {
                crop.is_some()
                    && selection.window.is_none()
                    && !selection.marks.is_empty()
                    && frame.size == size
                    && bounds.scaled(scale) == extent(size)
            });
            if frame.size == size {
                copy_shaded(
                    pixels,
                    &frame.pixels,
                    size,
                    visible,
                    direct.map(|selection| {
                        |pixels: &mut [u32]| selection.marks.render(pixels, extent(size), text)
                    }),
                );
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

            if direct.is_none()
                && let (Some(selection), Some(crop)) = (selection, crop)
            {
                let (area, source) = selection.source(bounds, frame);

                let marked = !selection.marks.is_empty();
                if selection.window.is_some() || marked {
                    let rendered: &[u32] = if marked {
                        scratch.clear();
                        scratch.extend_from_slice(&source.pixels);
                        selection.marks.render(scratch, extent(source.size), text);
                        scratch.as_slice()
                    } else {
                        source.pixels.as_slice()
                    };
                    blit(
                        pixels,
                        size,
                        area.scaled(scale),
                        source,
                        rendered,
                        crop.scaled(scale),
                    );
                }
            }
        } else {
            pixels.fill(0xff12_1212);
        }

        let mut canvas = Painter::new(pixels, (bounds.width, bounds.height), scale, shapes);
        let mut brush = canvas.widgets(text, &look.theme);
        let mut controls = self.controls;

        if selection.is_none() {
            controls.stage = toolbar::Stage::Selection;
        }

        let selected_tool = selection.and_then(|s| s.marks.selected().map(|(_, tool)| tool));
        let tool = selected_tool.unwrap_or(self.tool);
        let toolbar = Toolbar::new(bounds, controls, tool, self.mode_widths);

        if let Some(area) = candidate.filter(|rect| !rect.is_empty()) {
            let obstruction = toolbar.readout_obstruction();
            self.paint_crop(&mut brush, (name, selection), bounds, area, obstruction);
        }

        let feedback = |action| self.feedback.amount((id, Hit::Toolbar(action)), self.now);
        toolbar.paint(
            &mut brush,
            toolbar::Style {
                mode: self.mode,
                tool: self.tool,
                color: self.color,
                width: self.width,
                pointer: pointer.filter(|_| self.context.is_none() && self.typing.is_none()),
                feedback: &feedback,
                focus: self.focus.filter(|_| self.focused_output == Some(id)),
                history: selection
                    .map_or_else(Default::default, |selection| selection.marks.available()),
                controls,
                folder: self.folder,
            },
        );

        self.draw_dialogs(&mut brush, bounds, id, selection.is_some());
    }

    fn hover_candidate(
        &self,
        id: u32,
        name: &str,
        bounds: Rect,
        pointer: Option<Point>,
    ) -> Option<Rect> {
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
    }

    fn paint_crop(
        &self,
        brush: &mut stilra_ui::Brush<'_, '_>,
        source: (&str, Option<&Selection>),
        bounds: Rect,
        area: Rect,
        obstruction: Rect,
    ) {
        let (name, selection) = source;
        let confirmed = selection.is_some_and(|selection| selection.confirmed);
        let crop = CropFrame::new(bounds, area)
            .resizable(confirmed)
            .fixed_target(self.mode != Mode::Region);

        if let Some(frame) = self.frames.get(name) {
            let (source_area, source) =
                selection.map_or((bounds, frame.as_ref()), |s| s.source(bounds, frame));
            let rect = pixel_rect(area, source_area, source);
            let connector = (self.mode == Mode::Output).then_some(name);
            let mark = selection
                .and_then(|s| s.marks.selected())
                .map(|(outline, _)| logical_rect(outline, source_area, source));
            crop.readout(rect, connector)
                .avoid_for_readout(obstruction)
                .mark(mark)
                .paint(brush);
        } else {
            crop.paint(brush);
        }
    }

    fn draw_dialogs(
        &self,
        brush: &mut stilra_ui::Brush<'_, '_>,
        bounds: Rect,
        id: u32,
        selected: bool,
    ) {
        if let Some((_, menu)) = self.context.filter(|(output, _)| *output == id) {
            let mut view = Menu::default();
            view.popup_tint(0, self.feedback.amount((id, Hit::SaveAsMenu), self.now));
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
