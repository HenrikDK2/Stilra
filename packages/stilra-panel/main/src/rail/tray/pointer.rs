//! Primary clicks and drag-to-reorder gestures share the rail's button feedback.

use super::{ItemId, Kind, Screen, preferences::Edit};
use crate::{
    rail::app_menu::MenuAction, rail::rail_actions::RailAction, rail::widgets::drag_started,
};
use stilra_wlclient::{BUTTON_LEFT, BUTTON_RIGHT, PointerEvent};

pub(crate) struct Press {
    item: ItemId,
    start: (i32, i32),
    dragging: bool,
}

impl Screen {
    pub(crate) fn cancel_tray_press(&mut self) -> bool {
        if self.tray.input.press.take().is_none() {
            return false;
        }

        self.hover_rail(None);

        true
    }

    pub(crate) fn reorder_tray_pointer(&mut self, event: PointerEvent, serial: u32) -> bool {
        match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                x,
                y,
            } => {
                let at = (x.floor() as i32, y.floor() as i32);
                let target = self.tray_hit(at);

                if pressed {
                    let Some((_, item)) = target else {
                        return false;
                    };

                    self.rail_button(at.0, at.1, true);
                    self.tray.input.press = Some(Press {
                        item,
                        start: at,
                        dragging: false,
                    });

                    return true;
                }

                let Some(press) = self.tray.input.press.take() else {
                    return false;
                };

                let clicked = self.rail_button(at.0, at.1, false);

                if let Some((index, item)) = target {
                    if press.dragging || drag_started(press.start, at) {
                        if press.item != item {
                            let edit = Edit::Move {
                                source: press.item,
                                target: item,
                            };

                            self.rail_actions
                                .push(RailAction::Menu(MenuAction::TrayEdit(edit)));
                        }
                    } else if press.item == item && clicked == Some(index) {
                        self.tray_pointer(
                            item,
                            index,
                            serial,
                            PointerEvent::Button {
                                button: BUTTON_LEFT,
                                pressed: true,
                                x,
                                y,
                            },
                        );
                    }
                }

                true
            }
            PointerEvent::Move { x, y } => {
                let Some(press) = &mut self.tray.input.press else {
                    return false;
                };

                let at = (x.floor() as i32, y.floor() as i32);
                let source = press.item;
                let started = !press.dragging && drag_started(press.start, at);
                press.dragging |= started;

                if !press.dragging {
                    return false;
                }

                if started && let Some(rail) = &mut self.rail {
                    rail.pointer.take_press();
                }

                match self.tray_hit(at) {
                    Some((_, item)) if item != source => {
                        self.rail_button(at.0, at.1, true);
                    }
                    Some((index, _)) => self.hover_rail(Some(index)),
                    None => self.hover_rail(None),
                }

                true
            }
            _ => false,
        }
    }

    fn tray_hit(&self, at: (i32, i32)) -> Option<(usize, ItemId)> {
        let rail = self.rail.as_ref()?;
        let index = rail.hit(at.0, at.1)?;
        let Kind::Tray(item) = rail.widgets[index].kind else {
            return None;
        };

        Some((index, item))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Gesture {
    Menu,
    Context,
    Activate,
}

pub(super) fn gesture(
    button: u32,
    menu_only: bool,
    open: impl FnOnce() -> std::io::Result<bool>,
) -> std::io::Result<Gesture> {
    if button != BUTTON_RIGHT && !(button == BUTTON_LEFT && menu_only) {
        return Ok(Gesture::Activate);
    }
    Ok(if open()? {
        Gesture::Menu
    } else {
        Gesture::Context
    })
}

#[test]
fn menu_gestures_share_the_context_menu_fallback() {
    for (button, menu_only) in [(BUTTON_LEFT, true), (BUTTON_RIGHT, false)] {
        assert_eq!(
            gesture(button, menu_only, || Ok(false)).unwrap(),
            Gesture::Context
        );
        assert_eq!(
            gesture(button, menu_only, || Ok(true)).unwrap(),
            Gesture::Menu
        );
        assert!(
            gesture(button, menu_only, || Err(
                std::io::ErrorKind::BrokenPipe.into()
            ))
            .is_err()
        );
    }
    for (button, menu_only) in [(BUTTON_LEFT, false), (stilra_wlclient::BUTTON_MIDDLE, true)] {
        assert_eq!(
            gesture(button, menu_only, || panic!()).unwrap(),
            Gesture::Activate
        );
    }
}
