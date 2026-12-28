use super::*;
use crate::frame::{self, Inputs};
use stilra_notifications::Notifications;
use stilra_ui::Theme;

/// One-shot trim state for reclaiming cached shape masks and heap once animation settles.
#[derive(Default, PartialEq, Eq)]
pub(super) enum SettleTrim {
    #[default]
    Idle,
    Pending,
}

impl State {
    pub fn repaint(&mut self) {
        self.pacing.repainted();
        self.bars.invalidate();

        if let Some(view) = &mut self.view {
            view.invalidate();
        }
    }

    /// Bar-only step: repaint and damage just the changed bars. Nothing is committed when
    /// no bar moved a pixel; everything is repainted when a full paint is still due.
    pub(super) fn bar_frame(&mut self, fills: &[Rect]) {
        let (Some(view), Some(areas)) = (&mut self.view, self.bars.damage(fills)) else {
            return self.repaint();
        };

        let mut changed = false;

        for area in areas {
            view.invalidate_rect(area);
            changed = true;
        }

        if changed {
            self.pacing.repainted();
        }
    }

    /// Paint a pending frame: bars alone over their backdrops, or everything.
    pub(super) fn draw(
        &mut self,
        history: &Notifications,
        theme: &Theme,
        (queue, now, animating): (&QueueHandle<Self>, u64, bool),
        fills: Vec<Rect>,
    ) -> Result<()> {
        let Some(view) = &mut self.view else {
            return Ok(());
        };

        let surface = view.surface().clone();
        let scale = view.scale();
        let size = view.size();
        let area = Rect::new(0, 0, size.width as i32, size.height as i32);
        let full = self.bars.full();
        let fading_fills = self
            .stack
            .fading_fills(history, stilra_sys::time::instant());
        prepare_settle(animating, &mut self.sprites, &mut self.settle_trim);

        let sprites = animating.then_some(&mut self.sprites);

        if !full && view.pending() && view.damage().is_some() {
            sync_bar_damage(view, &self.bars, &fills);
        }

        let painted = view.paint_bands(&self.shm, queue, |buffer, physical, bands| {
            if animating {
                self.pacing.request(&surface, queue, now);
            }

            let stride = physical.width as usize;
            self.canvas.paint_bands(physical, buffer, bands, |pixels| {
                if !full && self.bars.restore(pixels, stride) {
                    Widgets::new(&mut self.text, theme, &mut self.shapes).draw(
                        pixels,
                        area,
                        scale,
                        |brush| Stack::paint_timers(brush, &fills),
                    );
                    return scale.units() < 120;
                }

                self.frost.paint(
                    (&mut self.frost_region, &surface, queue),
                    &mut self.shapes,
                    true,
                    |shapes| {
                        let inputs = Inputs {
                            history,
                            pointer: &self.pointer,
                            tint: &self.tint,
                            focus: &self.focus,
                            reply: &self.reply,
                            fills: &fills,
                            fading_fills: &fading_fills,
                        };
                        frame::paint(
                            (&mut self.text, theme, shapes),
                            pixels,
                            (area, scale, stride),
                            (&self.stack, &mut self.bars, sprites),
                            &inputs,
                        );
                    },
                );
                true
            });
        })?;

        if painted {
            stilra_app::profiling::milestone("notification-painted", [full.into(), 0, 0]);
            self.reply.painted(&self.stack, area);
            self.bars.painted(fills);
            finish_settle(&mut self.settle_trim, &mut self.shapes);
        }

        Ok(())
    }
}

/// Cards are kept painted only while they animate; transition to settled marks a one-shot trim.
fn prepare_settle(
    animating: bool,
    sprites: &mut crate::sprites::Sprites,
    settle_trim: &mut SettleTrim,
) {
    if animating {
        *settle_trim = SettleTrim::Idle;
    } else if !sprites.is_empty() {
        sprites.clear();
        *settle_trim = SettleTrim::Pending;
    }
}

/// Drop retained card masks and return unused heap once after the settled frame paints.
fn finish_settle(settle_trim: &mut SettleTrim, shapes: &mut Shapes) -> bool {
    if std::mem::take(settle_trim) != SettleTrim::Pending {
        return false;
    }

    shapes.clear_masks();
    stilra_sys::memory::release_unused_heap();
    true
}

/// Include every bar that diverged from the last committed fills before a deferred
/// bar-only commit submits its damage.
fn sync_bar_damage(view: &mut NamedView<u32>, bars: &Bars, fills: &[Rect]) {
    let Some(areas) = bars.damage(fills) else {
        view.invalidate();
        return;
    };

    for area in areas {
        view.invalidate_rect(area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;
    use stilra_wlclient::layer::Layer;
    use wayland_client::protocol::wl_registry::WlRegistry;

    struct PeerClient;

    impl LayerHandler for PeerClient {
        type Key = u32;
        fn layer_configure(&mut self, _: u32, _: Size) {}
        fn layer_closed(&mut self, _: u32) {}
    }

    impl ScaleHandler for PeerClient {
        type Key = u32;
        fn scale_changed(&mut self, _: u32, _: Scale) {}
    }

    stilra_wlclient::delegate_core!(PeerClient);
    stilra_wlclient::delegate_layer!(PeerClient);
    stilra_wlclient::delegate_scaling!(PeerClient);
    delegate_noop!(PeerClient: ignore WlRegistry);

    #[test]
    fn deferred_bar_commit_syncs_later_changed_bars_including_zero_width() {
        let (_socket, client) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(client).unwrap();
        let queue = connection.new_event_queue::<PeerClient>();
        let handle = queue.handle();
        let registry = connection.display().get_registry(&handle, ());
        let compositor: WlCompositor = registry.bind(1, 4, &handle, ());
        let shm: WlShm = registry.bind(2, 1, &handle, ());
        let shell: ZwlrLayerShellV1 = registry.bind(3, 4, &handle, ());

        let size = Size::new(360, 220);
        let layer =
            LayerSurface::builder(Layer::Overlay)
                .size(size)
                .build(&compositor, &shell, &handle, 1);
        let mut view = NamedView::new(1, layer, &Scaling::default(), &handle);
        view.configure(size);
        assert!(view.paint(&shm, &handle, |_, _| {}).unwrap());

        let top = Rect::new(12, 1, 336, 2);
        let bottom = Rect::new(12, 109, 336, 2);
        let stack = Stack {
            cards: [top, bottom]
                .into_iter()
                .enumerate()
                .map(|(index, timer)| Card {
                    id: index as u32 + 1,
                    area: Rect::new(0, timer.y - 1, 360, 100),
                    content: Rect::new(12, timer.y + 11, 336, 76),
                    title: Vec::new(),
                    body: Vec::new(),
                    reply: None,
                    progress: None,
                    more: None,
                    alpha: 255,
                    timer: Some(timer),
                })
                .collect(),
            targets: Vec::new(),
            width: 360,
            height: 220,
        };
        let mut bars = Bars::default();
        let pixels = vec![0u32; 360 * 220];
        bars.capture(&stack, &pixels, 360, Scale::ONE);
        bars.painted(vec![top, bottom]);

        // Tick 1: only top bar moved, commit deferred while slots are busy.
        let tick1 = [Rect::new(12, 1, 330, 2), bottom];
        for area in bars.damage(&tick1).unwrap() {
            view.invalidate_rect(area);
        }

        let grown_top = Rect::new(11, 0, 338, 4);
        let grown_bottom = Rect::new(11, 108, 338, 4);
        assert_eq!(view.damage(), Some([grown_top].as_slice()));

        // Tick 2: buffer release retries draw after bottom bar also drained to width 0.
        let tick2 = [Rect::new(12, 1, 326, 2), Rect::new(12, 109, 0, 2)];
        sync_bar_damage(&mut view, &bars, &tick2);
        assert_eq!(view.damage(), Some([grown_top, grown_bottom].as_slice()));

        // If full repaint became required, sync upgrades partial damage to full.
        bars.invalidate();
        sync_bar_damage(&mut view, &bars, &tick2);
        assert!(view.pending());
        assert!(view.damage().is_none());
    }

    #[test]
    fn settle_trims_sprites_and_shapes_once_without_repeating_on_bar_frames() {
        let mut slide = crate::slide_fixture::Slide::arrival();
        let scale = Scale::from_units(138);
        let area = Rect::new(0, 0, slide.stack.width, slide.height);
        let stride = scale.physical(area.width) as usize;
        let mut pixels = vec![0u32; stride * scale.physical(area.height) as usize];
        let mut shapes = Shapes::default();
        let mut sprites = crate::sprites::Sprites::default();
        let mut bars = Bars::default();
        let theme = slide.config.theme.clone();
        let stack = slide.placed(0);

        let now = stilra_sys::time::instant();
        let (fills, fading_fills) = (
            stack.timer_fills(&slide.history, now),
            stack.fading_fills(&slide.history, now),
        );
        let inputs = Inputs {
            history: &slide.history,
            pointer: &slide.pointer,
            tint: &slide.tint,
            focus: &slide.focus,
            reply: &slide.reply,
            fills: &fills,
            fading_fills: &fading_fills,
        };

        let mut settle_trim = SettleTrim::Idle;
        prepare_settle(true, &mut sprites, &mut settle_trim);
        assert!(frame::paint(
            (&mut slide.text, &theme, &mut shapes),
            &mut pixels,
            (area, scale, stride),
            (&stack, &mut bars, Some(&mut sprites)),
            &inputs,
        ));
        assert!(!sprites.is_empty());
        assert!(!finish_settle(&mut settle_trim, &mut shapes));

        // Transitioning to settled clears sprites and trims shape masks after the settled paint.
        prepare_settle(false, &mut sprites, &mut settle_trim);
        assert!(sprites.is_empty());
        assert!(settle_trim == SettleTrim::Pending);

        let _ = shapes.rounded(360, 100, 12, 1);
        assert!(shapes.mask_bytes() > 0);
        assert!(finish_settle(&mut settle_trim, &mut shapes));
        assert_eq!(shapes.mask_bytes(), 0);
        assert!(settle_trim == SettleTrim::Idle);

        // Subsequent 20 Hz bar frames must not trigger trim again.
        let _ = shapes.rounded(336, 2, 1, 0);
        let bar_bytes = shapes.mask_bytes();
        assert!(bar_bytes > 0);
        prepare_settle(false, &mut sprites, &mut settle_trim);
        assert!(!finish_settle(&mut settle_trim, &mut shapes));
        assert_eq!(shapes.mask_bytes(), bar_bytes);
    }
}
