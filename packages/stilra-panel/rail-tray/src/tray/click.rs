//! Clicks that go to the app of a tray icon, and the menu for an app that refuses them.
//!
//! Many apps have only a menu and answer `Activate` with an error. Others open their window,
//! which the compositor brings forward only with a token of the click.
use super::{Command, Gesture, Icons, Tray, gesture};
use crate::app_menu::AppMenu;
use stilra_tray::ItemId;
use wayland_client::protocol::wl_seat::WlSeat;

/// Where a press on a tray icon was, and its serial: a menu that opens later still needs it.
#[derive(Clone)]
pub struct Click {
    pub id: ItemId,
    pub index: usize,
    pub x: i32,
    pub y: i32,
    pub serial: u32,
    pub secondary: bool,
}

impl Click {
    pub fn menu_only(&self, tray: &Tray) -> bool {
        tray.items()
            .find(|item| item.handle == self.id)
            .is_some_and(|item| item.item_is_menu)
    }
}

impl Icons {
    /// Returns `true` when `command` is a primary tray click that should request an activation
    /// token before calling `activate`.
    pub fn needs_activation_token(&self, tray: &Tray, command: &Command) -> bool {
        let Command::Button { button, click } = command else {
            return false;
        };

        matches!(
            gesture(*button, click.menu_only(tray), || Ok(true)),
            Ok(Gesture::Activate)
        )
    }

    pub fn activate_tray(
        &mut self,
        tray: &mut Tray,
        click: Click,
        token: Option<&str>,
    ) -> std::io::Result<()> {
        tray.activate(click.id, (click.x, click.y), click.secondary, token)?;
        self.input.click = (!click.secondary).then_some(click);
        Ok(())
    }

    pub fn note_refused_click(&mut self, tray: Option<&Tray>) {
        let refused = tray.and_then(Tray::refused);

        if refused.is_some()
            && let Some(click) = self.input.click.take_if(|click| Some(click.id) == refused)
        {
            self.commands.push(Command::Refused(click));
        }
    }
}

pub fn make_tray_menu(click: &Click, seat: Option<&WlSeat>) -> AppMenu {
    let mut menu = AppMenu::with_rows(click.index, Vec::new());
    menu.grab = seat.cloned().map(|seat| (seat, click.serial));
    menu.tray = Some((click.id, Vec::new()));
    menu
}
