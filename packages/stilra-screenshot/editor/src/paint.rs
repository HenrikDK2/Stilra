use screenshot_annotations::{
    Point, Selection, Tool,
    raster::{blit, copy_shaded, extent, shade},
    selection::{logical_rect, pixel_rect, preview_rect},
};
use stilra_config::Look;
use stilra_ui::{
    Painter, Rect, Rgba, Scale, Shapes, Text, TextEdit,
    text::Style,
    widgets::{Badge, CropFrame, Menu},
};
use stilra_wlclient::still::Still;

use super::{
    Mode, Size, Topology,
    input::{Hit, SAVE_AS},
    toolbar::{self, Toolbar},
};

mod partial;
pub(super) use partial::{Shown, repaint};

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
        blur_scratch: &mut Vec<u32>,
        size: Size,
        scale: Scale,
        shapes: &mut Shapes,
        text: &mut Text,
        look: &Look,
    ) {
        let selection = self.selection.filter(|selection| selection.output == id);
        let crop = selection.and_then(|selection| selection.crop.rect());
        let candidate = self.candidate(id, name, bounds);

        if let Some(frame) = self.frames.get(name) {
            let visible = preview_rect(candidate.unwrap_or_default(), bounds, size);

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
                        |pixels: &mut [u32]| {
                            selection.marks.render_with(
                                pixels,
                                extent(size),
                                shapes,
                                blur_scratch,
                                text,
                            )
                        }
                    }),
                );
            } else {
                blit(
                    pixels,
                    size,
                    extent(size),
                    frame,
                    &frame.pixels,
                    extent(frame.size),
                );
                shade(pixels, size, visible);
            }

            if direct.is_none()
                && let (Some(selection), Some(crop)) = (selection, crop)
            {
                let (area, source) = selection.source(bounds, frame);

                let marked = !selection.marks.is_empty();
                if selection.window.is_some() || marked || frame.size != size {
                    let rendered: &[u32] = if marked {
                        scratch.clear();
                        scratch.extend_from_slice(&source.pixels);
                        selection.marks.render_with(
                            scratch,
                            extent(source.size),
                            shapes,
                            blur_scratch,
                            text,
                        );
                        scratch.as_slice()
                    } else {
                        source.pixels.as_slice()
                    };
                    blit(
                        pixels,
                        size,
                        preview_rect(crop, bounds, size),
                        source,
                        rendered,
                        pixel_rect(crop, area, source),
                    );
                }
            }
        } else {
            pixels.fill(0xff12_1212);
        }

        self.draw_overlays((id, name), (bounds, scale), pixels, (shapes, text, look));
    }

    /// The dimmable area: the selection, or what a click would select.
    fn candidate(&self, id: u32, name: &str, bounds: Rect) -> Option<Rect> {
        self.selection
            .filter(|selection| selection.output == id)
            .and_then(|selection| selection.crop.rect())
            .or_else(|| self.hover_candidate(id, name, bounds, self.pointer_on(id)))
    }

    fn pointer_on(&self, id: u32) -> Option<Point> {
        self.pointer
            .filter(|(output, _)| *output == id)
            .map(|(_, point)| point)
    }

    fn toolbar(&self, id: u32, bounds: Rect) -> (Toolbar, toolbar::Controls) {
        let selection = self.selection.filter(|selection| selection.output == id);
        let mut controls = self.controls;

        if selection.is_none() {
            controls.stage = toolbar::Stage::Selection;
        }

        let selected_tool = selection.and_then(|s| s.marks.selected().map(|(_, tool)| tool));
        let tool = selected_tool.unwrap_or(self.tool);

        (
            Toolbar::new(bounds, controls, tool, self.mode_widths),
            controls,
        )
    }

    pub fn draw_overlays(
        &self,
        (id, name): (u32, &str),
        (bounds, scale): (Rect, Scale),
        pixels: &mut [u32],
        (shapes, text, look): (&mut Shapes, &mut Text, &Look),
    ) {
        let selection = self.selection.filter(|selection| selection.output == id);
        let mut canvas = Painter::new(pixels, (bounds.width, bounds.height), scale, shapes);
        let mut brush = canvas.widgets(text, &look.theme);
        let (toolbar, controls) = self.toolbar(id, bounds);

        if let Some(area) = self
            .candidate(id, name, bounds)
            .filter(|rect| !rect.is_empty())
        {
            self.crop_frame((name, selection), bounds, area, &toolbar)
                .paint(&mut brush);
        }

        let feedback = |action| self.feedback.amount((id, Hit::Toolbar(action)), self.now);
        toolbar.paint(
            &mut brush,
            toolbar::Style {
                mode: self.mode,
                tool: self.tool,
                color: self.color,
                width: self.width,
                pointer: self
                    .pointer_on(id)
                    .filter(|_| self.context.is_none() && self.typing.is_none()),
                feedback,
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

    fn crop_frame<'n>(
        &self,
        (name, selection): (&'n str, Option<&Selection>),
        bounds: Rect,
        area: Rect,
        toolbar: &Toolbar,
    ) -> CropFrame<'n> {
        let confirmed = selection.is_some_and(|selection| selection.confirmed);
        let crop = CropFrame::new(bounds, area)
            .resizable(confirmed)
            .fixed_target(self.mode != Mode::Region);
        let Some(frame) = self.frames.get(name) else {
            return crop;
        };

        let (source_area, source) =
            selection.map_or((bounds, frame.as_ref()), |s| s.source(bounds, frame));
        let rect = pixel_rect(area, source_area, source);
        let connector = (self.mode == Mode::Output).then_some(name);
        let mark = selection
            .and_then(|s| s.marks.selected())
            .map(|(outline, _)| logical_rect(outline, source_area, source));

        crop.readout(rect, connector)
            .avoid_for_readout(toolbar.readout_obstruction())
            .mark(mark)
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
