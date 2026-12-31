use super::{CONTROLS, Command, SLIDERS, STEP_PERCENT, SliderKey};
use crate::dashboard::details::Kind;
impl crate::Screen {
    pub fn adjust_slider(&mut self, key: SliderKey) -> bool {
        if self.drawer.is_none() {
            return false;
        }

        if self.detail.is_some() {
            if self.options.focus == crate::dashboard::details::CardFocus::Row
                && let Some(row) = self.options.rows.get(self.options.selected)
                && let Kind::Level(target, current, _) = row.kind
            {
                self.commands
                    .push(Command::CardLevel(target, key.percent(current)));
                return true;
            }

            return false;
        }

        if self.media_key(key) {
            return true;
        }

        let Some(slot) = self
            .drawer_input
            .focus
            .current()
            .filter(|slot| SLIDERS.contains(slot))
        else {
            return false;
        };

        let control = CONTROLS[slot];
        self.commands.push(match (control, key) {
            (crate::dashboard::popup::Control::Brightness, SliderKey::Step(percent))
                if percent % STEP_PERCENT == 0 && i8::try_from(percent / STEP_PERCENT).is_ok() =>
            {
                Command::Step(control, (percent / STEP_PERCENT) as i8)
            }
            _ => Command::AdjustSlider(control, key),
        });

        true
    }
}

#[test]
fn brightness_arrow_uses_coarse_step_path() {
    use crate::dashboard::{
        drawer::{View, slot_of},
        popup::Control,
    };
    let mut screen = crate::Screen::default();
    screen.drawer = Some(View::Dashboard);
    screen.drawer_input.focus.set(slot_of(Control::Brightness));
    for step in [5, 10, -5, -10] {
        assert!(screen.adjust_slider(SliderKey::Step(step)));
        assert!(
            matches!(screen.commands.pop(),Some(Command::Step(Control::Brightness,n)) if i16::from(n)*5==step)
        );
    }
}
