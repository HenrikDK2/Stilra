use super::super::{Picker, PointerTarget, Rect, Target, save::Save};
impl Picker {
    pub(in crate::app) fn pointer_target(
        &self,
        footer: Rect,
        x: i32,
        y: i32,
        enabled: impl FnOnce() -> bool,
    ) -> PointerTarget {
        if let Some(save) = self.save.as_ref().filter(|save| save.replacing()) {
            return PointerTarget::Captured(save.replace_button(x, y).map(Target::Replace));
        }

        if let Some((area, dropdown)) = self.dropdown {
            if let Some(focus) = self.menu {
                if let Some((delta, _)) = dropdown
                    .page_buttons(focus)
                    .find(|(_, area)| area.contains(x, y))
                {
                    return PointerTarget::Captured(Some(Target::Page(delta)));
                }
                return PointerTarget::Captured(
                    dropdown
                        .options(focus)
                        .find(|(_, row)| row.contains(x, y))
                        .map(|(index, _)| Target::Option(index)),
                );
            }

            if area.contains(x, y) {
                return PointerTarget::Captured(Some(Target::Filter));
            }
        }

        if !footer.contains(x, y) {
            return PointerTarget::Outside;
        }

        if self.save.is_some() && Save::field(footer).contains(x, y) {
            return PointerTarget::Text;
        }

        PointerTarget::Captured(
            self.buttons
                .iter()
                .position(|button| button.contains(x, y))
                .filter(|&index| index == 0 || enabled())
                .map(Target::Footer),
        )
    }
}
