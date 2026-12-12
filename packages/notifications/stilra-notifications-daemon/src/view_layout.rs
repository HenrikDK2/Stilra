use super::*;
use stilra_wlclient::layer::Anchor;

impl State {
    pub(super) fn layout(&mut self, service: &Service, queue: &QueueHandle<Self>, now: u64) {
        let Some(output) = self.outputs.iter().next() else {
            return;
        };

        let physical = output.mode_size().unwrap_or((800, 600));
        let scale = output.scale().max(1);
        let bounds = (physical.0 / scale, physical.1 / scale);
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
        self.motion.sync(now, &stack.live());
        let extent = self.motion.extent(now).max(stack.height);

        if extent == 0 {
            self.hide();
            return;
        }

        for index in 0..self.base.targets.len() {
            if self.base.targets.get(index).map(|target| &target.command)
                != stack.targets.get(index).map(|target| &target.command)
            {
                self.pointer.forget(index);
                self.focus.forget(index);
            }
        }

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
            view.set_fallback(Scale::from_integer(scale));
            self.view = Some(view);
        }

        self.placement = Some(request);
    }
}
