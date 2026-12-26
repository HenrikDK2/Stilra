use super::*;
use stilra_app::ui::interact::PointerHit;
impl Dialog {
    pub fn hit(&self, layout: &Layout, x: f64, y: f64) -> PointerHit<usize> {
        let (x, y) = (x as i32, y as i32);

        if self.outcome != Outcome::Open {
            return PointerHit::None;
        }

        if let Some(selected) = self.picker {
            let count = self.request.challenge.users.len();

            if layout.controls[1].contains(x, y) {
                return PointerHit::Action(1);
            }

            return layout
                .options(selected, count)
                .find(|(_, rect)| rect.contains(x, y))
                .map_or(PointerHit::None, |(index, _)| PointerHit::Action(5 + index));
        }

        if layout.next_page.contains(x, y) {
            return PointerHit::Action(5);
        }

        match layout.controls.iter().position(|rect| rect.contains(x, y)) {
            Some(2) if self.prompt.is_some() => PointerHit::Text,
            Some(2) => PointerHit::None,
            Some(index) if self.enabled(index) => PointerHit::Action(index),
            _ => PointerHit::None,
        }
    }
}
