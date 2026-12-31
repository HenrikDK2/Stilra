use crate::popup::{Control, Detail};

mod actions;
mod drawer_header;
mod drawer_media;
mod drawer_tiles;
mod history;
mod slider_keys;

pub use drawer_media::{SECOND, next_tick};
pub use panel_dashboard::drawer::{media::position, *};

impl crate::Screen {
    /// Acts on a click in `zone` of control `index`; `None` is the keyboard.
    pub fn activate_control(&mut self, index: usize, zone: Option<Zone>) {
        if index >= CONTROLS.len() {
            if let Some(action) = self.drawer_actions().action(index) {
                self.commands.push(Command::Session(action));
                self.close_drawer();
            }

            return;
        }

        let control = CONTROLS[index];

        match zone {
            Some(Zone::Chevron) => self.drawer_detail(index),
            Some(Zone::Transport(button)) => self.commands.push(Command::Transport(button)),
            Some(Zone::Seek(at)) => {
                self.playback.drag = Some(at);
                self.damage_media();
            }
            None if control == Control::Media && self.playback.focus != MediaFocus::Title => {
                if let MediaFocus::Button(i) = self.playback.focus {
                    self.commands.push(Command::Transport(BUTTONS[i]));
                }
            }
            None | Some(Zone::Body) if control == Control::Media => {
                self.commands.push(Command::FocusPlayer);
            }
            Some(Zone::Track(percent)) => {
                self.drawer_input.slider_drag = Some((index, percent));
                self.commands.push(Command::Level(control, percent));
            }
            Some(Zone::Icon) if control == Control::Brightness => {}
            _ if matches!(
                control,
                Control::Wifi
                    | Control::Ethernet
                    | Control::Dnd
                    | Control::NightLight
                    | Control::Bluetooth
                    | Control::Volume
                    | Control::Microphone
                    | Control::Vpn
            ) =>
            {
                self.commands.push(Command::Activate(control));
            }

            _ if has_chevron(control) => self.drawer_detail(index),
            _ => {}
        }
    }

    /// Opens the detail card under control `index`, or closes it when it is open. One
    /// card at a time: opening another closes the current one.
    pub fn drawer_detail(&mut self, index: usize) {
        let Some(&control) = CONTROLS.get(index) else {
            return;
        };

        if !has_chevron(control) {
            return;
        }

        let detail = Detail::Status(control);

        // Sound has no compact form: its section always shows the full card.
        if self.drawer == Some(View::Section(Control::Volume)) && self.detail == Some(detail) {
            return;
        }

        self.answer_pairing(false);
        self.detail = (self.detail != Some(detail)).then_some(detail);

        if self.detail.is_some() {
            self.options.focus = crate::details::CardFocus::None;
        }

        if let Some(rail) = &self.rail {
            self.dirty[rail.widgets.len() + 4 + index] = true;
        }
    }

    /// The card that should show: slot of the open control and its full height.
    pub fn wanted_card(&self) -> Option<(usize, i32)> {
        self.drawer?;

        let Some(Detail::Status(control)) = self.detail else {
            return None;
        };

        let slot = slot_of(control).filter(|slot| self.drawer_tiles().shown(*slot))?;

        Some((slot, Card::height(&self.options)))
    }

    /// Finds the header button or row under the pointer.
    pub fn drawer_hit(&self, x: i32, y: i32) -> Option<Hit> {
        self.drawer?;
        let layout = self.drawer_layout();

        if self.section_closing || !layout.glass.contains(x, y) {
            return None;
        }

        if let Some((index, _)) = self
            .drawer_actions()
            .buttons(layout.header)
            .find(|(_, button)| button.bounds().contains(x, y))
        {
            return Some(Hit {
                index,
                zone: Zone::Body,
            });
        }

        let index = layout.hit(x, y)?;

        Some(Hit {
            index,
            zone: layout.zone(index, x, y),
        })
    }

    /// Dashboard geometry for the current output and card animation.
    pub fn drawer_layout(&self) -> Layout {
        let mut layout = self.full_drawer_layout();

        layout.glass = self.section_motion.revealed(layout.glass, layout.origin_y);

        layout
    }

    pub fn full_drawer_layout(&self) -> Layout {
        if let Some(View::Section(control)) = self.drawer {
            let anchor = self.rail.as_ref().and_then(|rail| {
                rail.widgets.iter().find(|widget| {
                    matches!(widget.kind, panel_rail_tray::widgets::Kind::Status(item)
                        if Control::from_icon(item.icon) == Some(control))
                })
            });

            let detail = self
                .wanted_card()
                .map_or(0, |(slot, height)| self.expand.laid_out(slot, height));
            return Layout::section(
                self.logical.1 as i32,
                anchor.map_or(Default::default(), |widget| widget.rect),
                control,
                self.drawer_tiles(),
                (detail, self.options.audio_device_height),
            );
        }

        let opened = self.expand.slot.map(|slot| Opened {
            slot,
            height: self.expand.height,
            full_height: self.expand.full_height,
        });

        Layout::new(
            self.logical.1 as i32,
            &self.drawer_tiles(),
            self.drawer_battery().is_some() || self.resource_usage().is_some(),
            opened,
        )
    }

    /// The open card's geometry, while one shows.
    pub fn drawer_card(&self) -> Option<Card> {
        self.expand.slot?;

        let layout = self.drawer_layout();

        (layout.detail.height > 0).then(|| {
            Card::new(
                layout.detail,
                &self.options,
                matches!(self.drawer, Some(View::Section(_))),
            )
        })
    }
}
