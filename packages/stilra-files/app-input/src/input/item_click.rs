use stilra_app::{
    ui::widgets::ItemClick,
    wl::{BUTTON_LEFT, PointerEvent},
};

use stilra_sys::time::monotonic_ns;

use files_app_state::{App, Host};
use files_view::theme::Animations;

pub trait ItemClickImpl {
    fn item_click_pointer(&mut self, event: PointerEvent);
    fn release_item_click(&mut self);
    fn damage_item(&mut self, index: usize);
}

impl<D: Host> ItemClickImpl for App<D> {
    fn item_click_pointer(&mut self, event: PointerEvent) {
        match event {
            PointerEvent::Button {
                pressed: true,
                button: BUTTON_LEFT,
                ..
            } if self.menu.is_none() && !self.flash.open() && !self.ops.overlays_list() => {
                if let Some(index) = self.hovered_pointer_row() {
                    let id = self.list.entries.visible()[index];

                    let click = if self.settings.animations == Animations::On {
                        ItemClick::press(self.list.entries.selected(id))
                    } else {
                        ItemClick::press_without_motion()
                    };

                    if let Some((previous, _, _)) = self.list.click.replace((index, id, click)) {
                        self.damage_item(previous);
                    }

                    self.damage_item(index);
                }
            }

            PointerEvent::Button {
                pressed: false,
                button: BUTTON_LEFT,
                ..
            }
            | PointerEvent::Leave => self.release_item_click(),
            PointerEvent::Move { .. }
                if self
                    .list
                    .click
                    .is_some_and(|(index, _, _)| self.hovered_pointer_row() != Some(index)) =>
            {
                self.release_item_click();
            }

            _ => {}
        }
    }

    fn release_item_click(&mut self) {
        if let Some((index, _, click)) = &mut self.list.click
            && !click.released()
        {
            let index = *index;

            if click.without_motion() {
                self.list.click = None;
            } else {
                click.release(monotonic_ns());
            }

            self.damage_item(index);
        }
    }

    fn damage_item(&mut self, index: usize) {
        let view = self.layout.list;
        let shown = view.cell(index, self.list.scroll).intersection(view.area());

        // Rows just out of sight may be drawn already and would scroll in unchanged.
        if shown.is_empty()
            && let Some(rows) = &mut self.window.viewport
        {
            rows.invalidate();
        }

        self.damage.add(shown);
    }
}
