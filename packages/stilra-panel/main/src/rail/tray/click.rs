//! Clicks that go to the app of a tray icon, and the menu for an app that refuses them.
//!
//! Many apps have only a menu and answer `Activate` with an error. Others open their window,
//! which the compositor brings forward only with a token of the click.
use super::{Command, Gesture, Kind, Screen, Tray, gesture};
use crate::{State, dashboard::popup::Detail, rail::app_menu::AppMenu};
use stilra_tray::ItemId;
use stilra_wlclient::activation::Activation;
use wayland_client::protocol::wl_seat::WlSeat;

/// Where a press on a tray icon was, and its serial: a menu that opens later still needs it.
#[derive(Clone)]
pub(crate) struct Click {
    pub id: ItemId,
    pub index: usize,
    pub x: i32,
    pub y: i32,
    pub serial: u32,
    pub secondary: bool,
}

impl Click {
    pub(super) fn menu_only(&self, tray: &Tray) -> bool {
        tray.items()
            .find(|item| item.handle == self.id)
            .is_some_and(|item| item.item_is_menu)
    }
}

impl Screen {
    /// Puts off a click that goes to the app until its token arrives; other commands come back.
    pub(super) fn ask_for_token(
        &mut self,
        tray: &Tray,
        (output, (activation, seat)): (u32, (&Activation<State>, &WlSeat)),
        command: Command,
    ) -> Option<Command> {
        let Command::Button { button, click } = &command else {
            return Some(command);
        };

        if !matches!(
            gesture(*button, click.menu_only(tray), || Ok(true)),
            Ok(Gesture::Activate)
        ) {
            return Some(command);
        }

        self.tray.input.click = None;
        let click = click.clone();
        activation.request_focus(seat, click.serial, move |state: &mut State, token| {
            if let Some(screen) = state.screens.get_mut(output) {
                screen
                    .tray
                    .commands
                    .push(Command::Activate(click, Some(token.to_owned())));
            }
        });
        None
    }

    pub(super) fn activate_tray(
        &mut self,
        tray: &mut Tray,
        click: Click,
        token: Option<&str>,
    ) -> std::io::Result<()> {
        tray.activate(click.id, (click.x, click.y), click.secondary, token)?;
        self.tray.input.click = (!click.secondary).then_some(click);
        Ok(())
    }

    pub(super) fn note_refused_click(&mut self, tray: Option<&Tray>) {
        let refused = tray.and_then(Tray::refused);

        if refused.is_some()
            && let Some(click) = self
                .tray
                .input
                .click
                .take_if(|click| Some(click.id) == refused)
        {
            self.tray.commands.push(Command::Refused(click));
        }
    }

    pub(super) fn tray_index(&self, id: ItemId) -> Option<usize> {
        let widgets = &self.rail.as_ref()?.widgets;
        widgets
            .iter()
            .position(|widget| widget.kind == Kind::Tray(id))
    }

    pub(super) fn show_tray_menu(&mut self, click: &Click, seat: Option<&WlSeat>) {
        let mut menu = AppMenu::with_rows(click.index, Vec::new());
        menu.grab = seat.cloned().map(|seat| (seat, click.serial));
        menu.tray = Some((click.id, Vec::new()));
        self.app_menu = Some(menu);
        self.detail = Some(Detail::AppMenu(click.index));
        self.tip.hover = None;
    }
}
