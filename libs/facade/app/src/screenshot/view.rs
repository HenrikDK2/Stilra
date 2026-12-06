use stilra_wlclient::{
    LayerSurface,
    layer::{Anchor, KeyboardInteractivity, Layer},
};

use super::{Editor, Result, extent, paint};

impl Editor {
    pub(super) fn update(
        &mut self,
        queue: &stilra_wlclient::wayland_client::QueueHandle<Self>,
    ) -> Result<Option<()>> {
        if self.displays.iter().next().is_none() {
            return Ok(None);
        }

        if let Some(selection) = &self.selection
            && self.displays.layer(selection.output).is_none()
        {
            return Ok(None);
        }

        let model = paint::Model {
            frames: &self.frames,
            topology: &self.topology,
            mode: self.mode,
            tool: self.tool,
            color: self.color,
            width: self.width,
            selection: self.selection.as_ref(),
            pointer: self.pointer,
            focus: self.focus,
            context: self.context,
            picker: self.picker.as_ref(),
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

                let caret = self.caret_damage.filter(|_| {
                    self.selection
                        .as_ref()
                        .is_some_and(|selection| selection.output == output.id())
                });

                if display.revision != self.revision || caret.is_some() {
                    let size = view.size();
                    let scale = view.scale();
                    let presented = view.paint(
                        |memory, _| {
                            display.pixels.resize(size.area(), 0);
                            model.draw(
                                output.id(),
                                output.name(),
                                display.bounds,
                                &mut display.pixels,
                                size,
                                scale,
                                &mut self.shapes,
                                &mut self.text,
                                &self.look,
                            );
                            let damage = caret
                                .filter(|_| display.revision == self.revision)
                                .map_or_else(
                                    || paint::damage(&display.previous, &display.pixels, size),
                                    |rect| crate::named::buffer_damage(rect, scale),
                                );
                            memory.copy_pixels(0, &display.pixels);
                            std::mem::swap(&mut display.previous, &mut display.pixels);
                            (damage, false)
                        },
                        |_| {},
                    )?;

                    if presented {
                        display.revision = self.revision;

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
}
