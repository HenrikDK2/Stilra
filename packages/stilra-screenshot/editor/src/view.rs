mod display;
mod upload;

pub(super) use display::Display;
use stilra_wlclient::{
    LayerSurface,
    layer::{Anchor, KeyboardInteractivity, Layer},
};

use super::{
    Editor, Result, Tool, extent, paint,
    toolbar::{Controls, Stage},
};

impl Editor {
    pub(super) fn advance_caret(&mut self) -> Option<u64> {
        let focused = self.typing.is_some() && self.seat.keyboard_focus().is_some();

        if focused != self.typing_focused {
            self.typing_focused = focused;
            self.change();
        }

        let edit = self.typing.as_mut()?;
        let (due, damage) =
            stilra_app::text_field::advance(edit, focused, stilra_wlclient::monotonic_ns());

        if let Some(rect) = damage {
            self.caret_damage = Some(rect);
        }

        due
    }

    fn toolbar_controls(&self) -> Controls {
        Controls {
            browse_destination: self.files.is_some(),
            ..self.controls
        }
    }

    pub(super) fn controls_on(&self, id: u32) -> Controls {
        let mut controls = self.toolbar_controls();

        if self
            .selection
            .as_ref()
            .is_none_or(|selection| selection.output != id)
        {
            controls.stage = Stage::Selection;
        }

        controls
    }

    pub(super) fn style_tool(&self, id: u32) -> Tool {
        self.selection
            .as_ref()
            .filter(|selection| selection.output == id)
            .and_then(|selection| selection.marks.selected().map(|(_, tool)| tool))
            .unwrap_or(self.tool)
    }

    pub(super) fn update(
        &mut self,
        queue: &stilra_wlclient::wayland_client::QueueHandle<Self>,
    ) -> Result<Option<()>> {
        if !self.outputs_available() {
            return Ok(None);
        }
        let now = stilra_wlclient::monotonic_ns();
        let model = paint::Model {
            frames: &self.frames,
            topology: &self.topology,
            mode: self.mode,
            tool: self.tool,
            color: self.color,
            width: self.width,
            selection: self.selection.as_ref(),
            pointer: self.pointer,
            feedback: &self.pointer_feedback,
            now: if self.animate_pointer { now } else { u64::MAX },
            target: self.target,
            controls: self.toolbar_controls(),
            mode_widths: self.mode_widths,
            folder: self
                .folder
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Folder"),
            focus: self.focus,
            focused_output: self.focused_output(),
            context: self.context,
            typing: self.typing.as_ref(),
            typing_focused: self.typing_focused,
            notice: self.notice.as_deref(),
        };

        self.displays.update(
            queue,
            |_| {
                LayerSurface::builder(Layer::Overlay)
                    .namespace("screenshot")
                    .anchor(Anchor::all())
                    .exclusive_zone(-1)
                    .keyboard(KeyboardInteractivity::Exclusive)
            },
            |output, display, mut view| -> Result<()> {
                display.bounds = extent(view.logical_size());
                display.scale = view.scale();

                // Keep keyboard focus for Escape while the desktop receives pointer input.
                if self.lifecycle.waiting() {
                    return wait_transparent(display, view, &self.empty_input);
                }
                let caret = self.caret_damage.filter(|_| {
                    self.selection
                        .as_ref()
                        .is_some_and(|selection| selection.output == output.id())
                });

                if display.revision != self.revision
                    || display.dirty
                    || caret.is_some()
                    || display.animated
                {
                    let size = view.size();
                    let scale = view.scale();
                    let animated = self.animate_pointer
                        && self
                            .pointer_feedback
                            .moving(now, |(id, _)| id == output.id());
                    let restore_input = display.transparent;
                    let presented = view.paint_frame(
                        |slot| {
                            let damage = render_display(
                                display,
                                &model,
                                (output.id(), output.name()),
                                (size, scale),
                                (caret, self.revision),
                                (&mut self.shapes, &mut self.text, &self.look),
                            );
                            slot.update_history(|history| upload::merge(history, damage, size));
                            let (memory, history) = slot.pixels();
                            upload::copy(size, history, &display.pixels, |at, pixels| {
                                memory.copy_pixels(at, pixels)
                            });
                            std::mem::swap(&mut display.previous, &mut display.pixels);
                            (damage, animated)
                        },
                        |surface| {
                            if restore_input {
                                surface.set_input_region(None)
                            }
                        },
                    )?;

                    if presented {
                        display.transparent = false;
                        display.revision = self.revision;
                        display.dirty = false;
                        display.animated = animated;

                        if caret.is_some() {
                            self.caret_damage = None;
                        }
                    }
                }

                Ok(())
            },
        )?;

        Ok(Some(()))
    }

    fn outputs_available(&self) -> bool {
        self.displays.iter().next().is_some()
            && self
                .selection
                .as_ref()
                .is_none_or(|selection| self.displays.output(selection.output).is_some())
    }
    fn focused_output(&self) -> Option<stilra_wlclient::OutputId> {
        self.pointer
            .map(|(output, _)| output)
            .or_else(|| self.seat.keyboard_focus())
    }
}

fn render_display(
    display: &mut super::Display,
    model: &paint::Model<'_>,
    (id, name): (u32, &str),
    (size, scale): (stilra_wlclient::Size, stilra_ui::Scale),
    (caret, revision): (Option<stilra_ui::Rect>, u64),
    (shapes, text, look): (&mut stilra_ui::Shapes, &mut stilra_ui::Text, &super::Look),
) -> stilra_wlclient::SurfaceDamage {
    let shown = model.shown(id, name, display.bounds, size, scale);
    if let (Some(last), Some(next)) = (&display.shown, &shown) {
        // In place: the caller swaps the buffers back.
        std::mem::swap(&mut display.previous, &mut display.pixels);
        let damage = paint::repaint(
            (last, next),
            &mut display.pixels,
            &mut display.scratch,
            |pixels| {
                let view = (display.bounds, scale);
                model.draw_overlays((id, name), view, pixels, (shapes, text, look));
            },
        );
        if let Some(damage) = damage {
            display.shown = shown;
            return damage;
        }
        std::mem::swap(&mut display.previous, &mut display.pixels);
    }
    display.shown = shown;

    display.pixels.resize(size.area(), 0);
    model.draw(
        id,
        name,
        display.bounds,
        &mut display.pixels,
        &mut display.scratch,
        size,
        scale,
        shapes,
        text,
        look,
    );
    caret
        .filter(|_| display.revision == revision && !display.dirty && !display.animated)
        .map_or_else(
            || paint::damage::between(&display.previous, &display.pixels, size),
            |rect| stilra_app::buffer_damage(rect, scale),
        )
}

fn wait_transparent(
    display: &mut super::Display,
    mut view: stilra_app::ViewFrame<'_, Editor, stilra_wlclient::SurfaceDamage>,
    empty_input: &super::WlRegion,
) -> Result<()> {
    if !display.transparent {
        let pixels = view.size().area();
        display.transparent = view.paint_frame(
            |slot| {
                slot.update_history(|history| *history = Default::default());
                slot.pixels().0.fill_pixels(0, pixels, 0);
                (Default::default(), false)
            },
            |surface| surface.set_input_region(Some(empty_input)),
        )?;
        display.previous.clear();
        display.shown = None;
        display.dirty = true;
    }
    Ok(())
}
