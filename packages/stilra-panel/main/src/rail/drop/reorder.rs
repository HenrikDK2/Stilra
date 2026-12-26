use super::{DOCK_TILE, DndAction, Press, State, protocol};
use stilra_wlclient::{BUTTON_LEFT, PointerEvent};

impl State {
    pub(crate) fn dock_press(
        &mut self,
        output: u32,
        event: PointerEvent,
        rail_action: Option<usize>,
        origin: Option<u64>,
    ) -> bool {
        let Some(drop) = &mut self.dock_drop else {
            return false;
        };

        let Some(device) = drop.device.as_ref() else {
            return false;
        };
        let Some(screen) = self.screens.get_mut(output) else {
            return false;
        };

        let serial = self.seat.serial();

        match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            } => {
                let at = (x as i32, y as i32);
                let Some(rail) = &screen.rail else {
                    return false;
                };

                let Some(app) = rail
                    .hit(at.0, at.1)
                    .and_then(|index| rail.app_at(index))
                    .filter(|app| app.installed)
                else {
                    return false;
                };

                drop.press = Some(Press {
                    output,
                    key: app.key.clone(),
                    at,
                    serial,
                });
                true
            }
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: false,
                ..
            } => {
                let Some(press) = drop.press.take() else {
                    return false;
                };

                if press.output == output
                    && let Some(rail) = &screen.rail
                    && let Some(index) = rail_action
                    && rail.app_at(index).is_some_and(|app| app.key == press.key)
                    && let Some(action) = crate::rail::rail_actions::primary(rail, index, origin)
                {
                    screen.rail_actions.push(action);
                }

                true
            }
            PointerEvent::Move { x, y }
                if drop.press.as_ref().is_some_and(|press| {
                    press.output == output
                        && crate::rail::widgets::drag_started(press.at, (x as i32, y as i32))
                }) =>
            {
                let press = drop.press.take().expect("the guard found a press");
                if let Some(rail) = &mut screen.rail {
                    rail.cancel_dock_press();
                }
                let Some(surface) = &screen.surface else {
                    return false;
                };

                let source = drop
                    .manager
                    .create_data_source(&self.text_queue, protocol::Source);
                source.offer(DOCK_TILE.into());
                source.set_actions(DndAction::Copy);
                device.start_drag(Some(&source), surface, None, press.serial);
                drop.source = Some((source, press.key));
                screen.close_tip();
                screen.hover_rail(None);

                true
            }

            PointerEvent::Leave => {
                drop.press = None;
                false
            }
            _ => false,
        }
    }
}
