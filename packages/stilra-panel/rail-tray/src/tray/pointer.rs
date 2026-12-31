//! Primary clicks and drag-to-reorder gestures share the rail's button feedback.

use super::{Icons, ItemId, Kind, preferences::Edit};
use crate::{
    app_menu::MenuAction,
    rail_actions::RailAction,
    widgets::{Rail, drag_started},
};
use stilra_wlclient::{BUTTON_LEFT, BUTTON_RIGHT, PointerEvent};

pub struct Press {
    pub item: ItemId,
    pub start: (i32, i32),
    pub dragging: bool,
}

/// Host callbacks needed while tracking a tray drag-to-reorder gesture.
pub trait TrayReorderHost {
    fn rail_mut(&mut self) -> Option<&mut Rail>;
    fn rail(&self) -> Option<&Rail>;
    fn tray_mut(&mut self) -> &mut Icons;
    fn rail_actions_mut(&mut self) -> &mut Vec<RailAction>;
    fn rail_button(&mut self, x: i32, y: i32, pressed: bool) -> Option<usize>;
    fn hover_rail(&mut self, index: Option<usize>);
}

#[inline]
pub fn tray_hit(rail: Option<&Rail>, at: (i32, i32)) -> Option<(usize, ItemId)> {
    let rail = rail?;
    let index = rail.hit(at.0, at.1)?;
    let Kind::Tray(item) = rail.widgets[index].kind else {
        return None;
    };

    Some((index, item))
}

pub fn cancel_tray_press(host: &mut impl TrayReorderHost) -> bool {
    if host.tray_mut().input.press.take().is_none() {
        return false;
    }

    host.hover_rail(None);
    true
}

pub fn reorder_tray_pointer(
    host: &mut impl TrayReorderHost,
    event: PointerEvent,
    serial: u32,
) -> bool {
    match event {
        PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed,
            x,
            y,
        } => {
            let at = (x.floor() as i32, y.floor() as i32);
            let target = tray_hit(host.rail(), at);

            if pressed {
                let Some((_, item)) = target else {
                    return false;
                };

                host.rail_button(at.0, at.1, true);
                host.tray_mut().input.press = Some(Press {
                    item,
                    start: at,
                    dragging: false,
                });

                return true;
            }

            let Some(press) = host.tray_mut().input.press.take() else {
                return false;
            };

            let clicked = host.rail_button(at.0, at.1, false);

            if let Some((index, item)) = target {
                if press.dragging || drag_started(press.start, at) {
                    if press.item != item {
                        let edit = Edit::Move {
                            source: press.item,
                            target: item,
                        };

                        host.rail_actions_mut()
                            .push(RailAction::Menu(MenuAction::TrayEdit(edit)));
                    }
                } else if press.item == item && clicked == Some(index) {
                    host.tray_mut().push_pointer(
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
            let at = (x.floor() as i32, y.floor() as i32);
            let (source, started, dragging) = {
                let Some(press) = &mut host.tray_mut().input.press else {
                    return false;
                };
                let started = !press.dragging && drag_started(press.start, at);
                press.dragging |= started;
                (press.item, started, press.dragging)
            };

            if !dragging {
                return false;
            }

            if started && let Some(rail) = host.rail_mut() {
                rail.pointer.take_press();
            }

            match tray_hit(host.rail(), at) {
                Some((_, item)) if item != source => {
                    host.rail_button(at.0, at.1, true);
                }
                Some((index, _)) => host.hover_rail(Some(index)),
                None => host.hover_rail(None),
            }

            true
        }
        _ => false,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Gesture {
    Menu,
    Context,
    Activate,
}

pub fn gesture(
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
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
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
