mod pairing;

use crate::{
    dashboard::popup::{Control, Detail},
    render::screen::Screen,
};
use std::time::Instant;

pub use panel_dashboard::details::*;

/// What the rail popups paint besides the shared content.
pub struct DetailData<'a> {
    pub desktop: &'a crate::session::desktop::Desktop,
    pub menu: Option<&'a mut crate::rail::app_menu::AppMenu>,
    pub tip: Option<&'a crate::rail::app_tip::Tip>,
    pub previews: Option<&'a crate::rail::previews::Previews>,
    pub calendar: &'a crate::dashboard::calendar::Calendar,
    pub zerotier: &'a mut crate::zerotier::Panel,
    pub live: &'a mut crate::dashboard::live::Capture,
}

impl Screen {
    pub fn audio_tab(&mut self, applications: bool) {
        if self.options.applications() != applications {
            self.options.next_audio = Some(if applications {
                AudioPage::Applications
            } else {
                AudioPage::Devices
            });
            self.options.selected = 0;
            self.options.scroll = None;
            self.damage_detail();
        }
    }

    pub fn refresh_details(&mut self, content: &mut crate::Content) {
        let services = &content.services;
        let service_event = std::mem::take(&mut self.options.refresh_rows);
        let art_changed = std::mem::take(&mut self.options.refresh_art);

        let control = match self.detail {
            Some(Detail::Status(control)) => Some(control),
            _ => None,
        };

        let switched = self.options.control != control;

        let next_audio = self.options.next_audio.take();
        let page_changed = next_audio.is_some();

        if !switched
            && next_audio.is_none()
            && (!(service_event || art_changed) || control.is_none())
        {
            return;
        }

        if switched {
            self.options.history = Default::default();
            self.options.reply = None;
            self.options.scroll = None;
            self.options.focus = CardFocus::None;
            self.options.audio = AudioPage::Devices;
            self.options.audio_device_height = 0;
        } else if let Some(page) = next_audio {
            if matches!(page, AudioPage::Applications) {
                self.options.audio_device_height =
                    crate::dashboard::drawer::Card::height(&self.options);
            }

            self.options.audio = page;
        }

        let side = self.scale.physical(notices::APP_ICON_SIZE) as u32;
        let rows = rows::snapshot(
            control,
            services.view(),
            &mut content.text,
            self.options.applications(),
            |app| content.icons.ready(app, side, switched || service_event),
        );
        let pairing = (control == Some(Control::Bluetooth))
            .then(|| self.refresh_pairing(services, &rows))
            .flatten();

        if !switched && rows == self.options.rows {
            if let Some(index) = pairing {
                self.options.selected = index;
            }

            return;
        }

        let kept = self.options.selected_in(control, &rows);

        // Sound devices glide when the default one moves to the top of its list.
        let animate = content.config.dock_motion == crate::config::DockMotion::Animate
            && crate::dashboard::drawer::animated();
        let glide = !switched
            && control == Some(Control::Volume)
            && !self.options.applications()
            && !page_changed;
        // Notification entries slide in and out, and the others glide over the gap.
        let moving_notices = !switched && animate && control == Some(Control::Notifications);
        let old_tops = (glide || moving_notices).then(|| self.options.keyed_tops());
        let (rows, kept) = self.options.with_departures(rows, kept, moving_notices);

        self.options.control = control;
        self.options.rows = rows;
        self.options.properties = Default::default();
        self.options.slide = match old_tops {
            Some(old) => slide::Slide::between(&old, &self.options.keyed_tops(), Instant::now()),
            None => Default::default(),
        };
        self.drawer_input.card_hit = None;
        self.drawer_input.card_pointer = Default::default();
        self.options.selected = pairing.unwrap_or_else(|| match (switched, kept) {
            (false, Some(index)) => index,
            _ => self.options.first_selectable(),
        });

        if kept.is_none()
            && matches!(
                self.options.reply,
                Some((Prompt::Reply(_) | Prompt::Password(_), _))
            )
        {
            self.options.reply = None;
        }

        if control == Some(Control::Notifications) {
            self.options.index_history();
        }
        self.damage_detail();
    }

    pub fn damage_detail(&mut self) {
        if self.drawer.is_some()
            && let Some(rail) = &self.rail
        {
            self.dirty[rail.widgets.len() + 3] = true;
        }
    }

    pub fn choose(&mut self) {
        if matches!(self.options.reply, Some((Prompt::Bluetooth(..), _))) {
            return;
        }

        let Some(row) = self.options.rows.get(self.options.selected) else {
            return;
        };

        if row.kind == Kind::Property {
            self.options.properties.pending = Some(self.options.selected);
            return;
        }

        if let Kind::Level(target, _, muted) = row.kind {
            self.commands
                .push(crate::dashboard::drawer::Command::CardMute(target, !muted));
            return;
        }

        let Some(action) = row.action.clone() else {
            return;
        };

        match action {
            Action::Reply(id) => {
                self.options.reply = Some((
                    Prompt::Reply(id),
                    stilra_app::text_field::Credential::field(4096),
                ));
                self.options.index_history();
            }
            Action::Secure(path) => {
                self.options.scroll = None;
                self.options.reply = Some((
                    Prompt::Password(path),
                    stilra_app::text_field::Credential::field(4096),
                ));
            }
            action => self
                .commands
                .push(crate::dashboard::drawer::Command::Choose(action)),
        }

        self.damage_detail();
    }
}
