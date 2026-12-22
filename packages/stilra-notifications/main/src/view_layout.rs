use super::*;
use stilra_wlclient::layer::Anchor;

impl State {
    pub(super) fn layout(&mut self, service: &Service, queue: &QueueHandle<Self>, now: u64) {
        let placed = self.placement.map(|(id, ..)| id);
        let Some(output) = toast_output(&self.outputs, placed, &self.focused_output) else {
            return;
        };

        let physical = output.oriented_mode_size().unwrap_or((800, 600));
        let fallback_scale = Scale::from_integer(output.scale().max(1));
        let scale = self
            .view
            .as_ref()
            .filter(|_| self.placement.is_some_and(|(id, ..)| id == output.id()))
            .map(|view| view.scale())
            .unwrap_or(fallback_scale);
        let bounds = logical_bounds(physical, scale);
        let config = &service.config;

        if service.server.history().toasts().count() <= config.count {
            self.revealed = 0;
        }

        let stack = Stack::layout(
            config,
            service.server.history(),
            &mut self.text,
            bounds,
            (self.reply.id(), config.count + self.revealed),
        );

        if self.reply.layout(&stack) {
            self.focus.set(None);
        }

        let anchor = config.anchor;
        self.motion.edge = if anchor.contains(Anchor::Right) {
            Edge::Right
        } else if anchor.contains(Anchor::Left) {
            Edge::Left
        } else {
            Edge::Vertical
        };
        self.motion.sync(now, stack.live());
        let extent = self.motion.extent(now).max(stack.height);

        if extent == 0 {
            self.hide();
            return;
        }

        self.base
            .forget_replaced(&stack, &mut self.pointer, &mut self.focus);

        let width = if stack.width > 0 {
            stack.width
        } else {
            self.base.width
        };
        let size = Size::new(width as u32, extent as u32);
        self.surface_height = extent;
        self.base = Stack { width, ..stack };
        let request = (output.id(), config.anchor, config.margin, size);

        if self.placement == Some(request) {
            return;
        }

        let margin = config.margin;

        if let Some(role) = &self.role
            && self.placement.is_some_and(|(id, ..)| id == output.id())
        {
            role.set_anchor(config.anchor);
            role.set_margin(margin, margin, margin, margin);
            role.set_size(size.width, size.height);
            self.view.as_ref().unwrap().surface().commit();
        } else {
            // Drop state tied to the previous wl_surface before replacing it.
            self.frost_region = FrostRegion::default();
            self.pointer = Interact::default();
            self.pointer_inside = false;
            self.tint = ActionTint::default();
            self.last_frame = 0;
            self.clock.reset();

            let layer = LayerSurface::builder(Layer::Overlay)
                .namespace("notifications")
                .anchor(config.anchor)
                .output(output.wl_output())
                .size(size)
                .margin(margin, margin, margin, margin)
                .keyboard(KeyboardInteractivity::OnDemand)
                .build(&self.compositor, &self.shell, queue, output.id());
            self.role = Some(layer.role().clone());
            let mut view = NamedView::new(output.id(), layer, &self.scaling, queue);
            view.set_fallback(fallback_scale);
            self.view = Some(view);
        }

        self.placement = Some(request);
    }
}

/// Shown toasts stay on the output they are `placed` on; the first of a new stack goes to
/// the one named `focused`, where the user is.
fn toast_output<'a>(
    outputs: &'a Outputs,
    placed: Option<u32>,
    focused: &str,
) -> Option<&'a stilra_wlclient::Output> {
    placed
        .and_then(|id| outputs.get(id))
        .or_else(|| outputs.iter().find(|output| output.name() == focused))
        .or_else(|| outputs.iter().next())
}

fn logical_bounds(physical: (i32, i32), scale: Scale) -> (i32, i32) {
    let units = i64::from(scale.units());
    let to_logical =
        |px: i32| ((i64::from(px.max(0)) * 120) / units).clamp(1, i64::from(i32::MAX)) as i32;
    (to_logical(physical.0), to_logical(physical.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_bounds_respects_fractional_scale() {
        assert_eq!(
            logical_bounds((1920, 1080), Scale::from_units(180)),
            (1280, 720)
        );
        assert_eq!(
            logical_bounds((1080, 1920), Scale::from_units(150)),
            (864, 1536)
        );
    }
}
