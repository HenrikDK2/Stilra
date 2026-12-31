use crate::Screen;
use panel_dashboard::Detail;
use panel_rail::Content;
use panel_rail_tray::{
    rail_actions::RailAction,
    tray::{
        self, Icons, TrayMenuRefresh, TrayReorderHost, cancel_tray_press, invalidate_tray_icons,
        make_tray_menu, refresh_tray_menu, reorder_tray_pointer, settings,
    },
    widgets::{Kind, Rail},
};
use stilra_tray::{ItemId, Tray};
use stilra_wlclient::PointerEvent;
use wayland_client::protocol::wl_seat::WlSeat;

impl TrayReorderHost for Screen {
    fn rail_mut(&mut self) -> Option<&mut Rail> {
        self.rail.as_mut()
    }

    fn rail(&self) -> Option<&Rail> {
        self.rail.as_ref()
    }

    fn tray_mut(&mut self) -> &mut Icons {
        &mut self.tray
    }

    fn rail_actions_mut(&mut self) -> &mut Vec<RailAction> {
        &mut self.rail_actions
    }

    fn rail_button(&mut self, x: i32, y: i32, pressed: bool) -> Option<usize> {
        Screen::rail_button(self, x, y, pressed)
    }

    fn hover_rail(&mut self, index: Option<usize>) {
        Screen::hover_rail(self, index);
    }
}

impl Screen {
    pub fn cancel_tray_press(&mut self) -> bool {
        cancel_tray_press(self)
    }

    pub fn reorder_tray_pointer(&mut self, event: PointerEvent, serial: u32) -> bool {
        reorder_tray_pointer(self, event, serial)
    }

    pub fn tray_settings_page(&mut self, content: &Content, page: usize) {
        if let Some(menu) = &mut self.app_menu
            && settings::set_page(menu, content.services.tray.as_ref(), &content.config, page)
            && let Some(popup) = &mut self.popup
        {
            popup.dirty = true;
        }
    }

    pub fn layout_tray(&mut self, content: &Content) {
        let Some(rail) = &mut self.rail else {
            return;
        };

        if rail.sync_tray_slots(content.services.tray.as_ref(), &content.config) {
            if let Some(damage) = rail.layout_indicators() {
                self.damage_indicators(damage);
            } else {
                self.tip_hovered(None);
            }

            self.cancel_tray_press();
            self.check_app_menu();
        }
    }

    pub fn invalidate_tray_icon(&mut self, name: &str, tray: Option<&Tray>) {
        invalidate_tray_icons(self.rail.as_ref(), &mut self.dirty, name, tray);

        if self
            .app_menu
            .as_ref()
            .is_some_and(|menu| menu.shows_tray_icon(name))
            && let Some(popup) = &mut self.popup
        {
            popup.dirty = true;
        }
    }

    pub fn tray_pointer(
        &mut self,
        id: ItemId,
        index: usize,
        serial: u32,
        event: PointerEvent,
    ) -> bool {
        self.tray.push_pointer(id, index, serial, event)
    }

    pub fn tray_tip(&self, index: usize) -> Option<(&str, &str)> {
        self.tray.tip_for(self.rail.as_ref(), index)
    }

    pub fn refresh_tray(&mut self, tray: Option<&Tray>) {
        self.tray.refresh_tips(tray);

        if let Some(rail) = &self.rail {
            for (index, widget) in rail.widgets.iter().enumerate() {
                if matches!(widget.kind, Kind::Tray(_)) {
                    self.dirty[index + 1] = true;
                }
            }
        }

        self.tray.note_refused_click(tray);
        if let Some(menu) = &mut self.app_menu {
            match refresh_tray_menu(menu, tray) {
                TrayMenuRefresh::Unchanged => {}
                TrayMenuRefresh::Dirty => {
                    if let Some(popup) = &mut self.popup {
                        popup.dirty = true;
                    }
                }
                TrayMenuRefresh::Close => self.close_app_menu(),
            }
        }
    }

    pub fn tray_command(
        &mut self,
        tray: &mut Tray,
        seat: Option<&WlSeat>,
        command: tray::Command,
    ) -> std::io::Result<()> {
        if let Some(click) =
            self.tray
                .run_command(self.rail.as_ref(), &mut self.app_menu, tray, command)?
        {
            self.app_menu = Some(make_tray_menu(&click, seat));
            self.detail = Some(Detail::AppMenu(click.index));
            self.tip.hover = None;
        }
        Ok(())
    }
}
