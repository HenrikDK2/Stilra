use super::*;
fn cursor(hit: PointerHit<usize>) -> PointerHit<()> {
    if hit.action().is_some() {
        PointerHit::Action(())
    } else if matches!(hit, PointerHit::Text) {
        PointerHit::Text
    } else {
        PointerHit::None
    }
}
impl Password {
    fn hit(&self, bounds: Rect, x: f64, y: f64) -> (PointerHit<usize>, Option<usize>) {
        if self.busy {
            return (PointerHit::None, None);
        }
        let card = modal(bounds);
        let at = |r: Rect| r.contains(x as i32, y as i32);
        if let Some(index) = [NEW, CONFIRM]
            .into_iter()
            .find(|&i| self.protected && at(field(card, i).input().offset(0, 4)))
        {
            return (PointerHit::Text, Some(index));
        }
        if let Some(index) = card.buttons().into_iter().position(at)
            && (index == 0 || self.valid())
        {
            return (PointerHit::Action(CANCEL + index), Some(CANCEL + index));
        }
        (PointerHit::None, None)
    }

    pub(in crate::app::network::sharing) fn retarget(
        &mut self,
        bounds: Rect,
        x: f64,
        y: f64,
    ) -> PointerHit<()> {
        let (hit, _) = self.hit(bounds, x, y);
        self.pointer.track(hit.action(), monotonic_ns());
        cursor(hit)
    }

    pub(in crate::app::network::sharing) fn pointer(
        &mut self,
        text: &mut Text,
        bounds: Rect,
        event: PointerEvent,
    ) -> (PointerHit<()>, bool, Option<Decision>) {
        if self.busy {
            return (PointerHit::None, false, None);
        }
        let (hit, target) = event
            .position()
            .map_or((PointerHit::None, None), |(x, y)| self.hit(bounds, x, y));
        let now = monotonic_ns();
        let (changed, action) = match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                ..
            } => {
                if pressed {
                    self.focus.pointer(target, now);
                }
                (true, self.pointer.button(hit, pressed, now).1)
            }
            _ => (self.pointer.track(hit.action(), now), None),
        };
        let edited = self
            .fields
            .get_mut(self.focus.stop())
            .is_some_and(|edit| text_field::pointer(edit, text, event));
        (
            cursor(hit),
            changed || edited,
            action.and_then(|stop| self.activate(stop)),
        )
    }
}
