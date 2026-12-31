//! Rail tooltips after a short hover.

use crate::{
    Content, Screen, State,
    dashboard::popup::{Control, Detail},
    input::SurfaceKey,
    rail::widgets::Kind,
};

use std::{io, time::Duration};
use stilra_app::Timeout;
use stilra_raster::IconKind;
use stilra_ui::{Rect, widgets::Tooltip};
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::REQ_PREVIEW_SINCE;
use wayland_client::Proxy;

/// Hover time before the tooltip opens.
const DELAY: Duration = Duration::from_millis(500);

const PREVIEW_GRACE_NS: u64 = 300_000_000;

pub struct Tip {
    name: String,
    description: String,
}

#[derive(Default)]
pub(crate) struct TipState {
    /// App tile under the pointer, waiting for the tooltip delay.
    pub(crate) hover: Option<usize>,
    /// The tooltip timer must be restarted or cancelled.
    arm: bool,
    pub(crate) shown: Option<Tip>,
}

impl Tip {
    pub fn widget(&self) -> Tooltip<'_> {
        Tooltip::new(&self.name).detail(&self.description)
    }
}

impl Screen {
    /// Only a different dock tile replaces an open preview during pointer motion.
    pub fn keep_preview_on_rail(&self, index: Option<usize>) -> bool {
        let Some(Detail::Previews(anchor)) = self.detail else {
            return false;
        };

        self.previews.is_some()
            && !index.is_some_and(|index| {
                index != anchor
                    && self
                        .rail
                        .as_ref()
                        .is_some_and(|rail| matches!(rail.widgets[index].kind, Kind::Dock(_)))
            })
    }

    fn preview_hovered(&self, pointer: SurfaceKey, position: (f64, f64), anchor: usize) -> bool {
        if pointer.popup {
            return self
                .popup
                .as_ref()
                .is_some_and(|popup| popup.detail == Detail::Previews(anchor));
        }

        let Some(tile) = self.rail.as_ref().and_then(|rail| rail.widgets.get(anchor)) else {
            return false;
        };

        // Extend the tile's hit area toward the popup across the blank rail margin.
        let corridor = Rect::from_edges(
            tile.rect.x,
            tile.rect.y,
            crate::rail::paint::RAIL_WIDTH,
            tile.rect.bottom(),
        );

        !tile.invisible() && corridor.contains(position.0.floor() as i32, position.1.floor() as i32)
    }

    /// The rail widget under the pointer changed; restarts the tooltip delay when it is
    /// another app tile.
    pub fn tip_hovered(&mut self, index: Option<usize>) {
        let tile = index
            .filter(|&index| {
                self.rail.as_ref().is_some_and(|rail| {
                    matches!(
                        rail.widgets[index].kind,
                        Kind::Dock(_)
                            | Kind::Tray(_)
                            | Kind::Status(_)
                            | Kind::Layout(_)
                            | Kind::ZeroTier { .. }
                            | Kind::Clock
                    )
                })
            })
            .filter(|_| self.app_menu.is_none() && self.drawer.is_none());

        if self.tip.hover == tile {
            return;
        }

        self.tip.hover = tile;
        self.tip.arm = true;
        self.close_tip();
    }

    pub fn close_tip(&mut self) {
        if matches!(self.detail, Some(Detail::AppTip(_) | Detail::Previews(_))) {
            self.detail = None;
        }

        // The tip text stays for the closing fade; the next tooltip replaces it.
        self.previews = None;
    }

    /// Rewrites an open indicator or tray tooltip whose text changed, such as the
    /// volume percentage while it is shown.
    pub fn refresh_tip(&mut self, content: &Content) {
        let Some(Detail::AppTip(index)) = self.detail else {
            return;
        };

        let Some(kind) = self
            .rail
            .as_ref()
            .and_then(|rail| rail.widgets.get(index))
            .map(|widget| widget.kind)
        else {
            return;
        };

        let Some((name, description)) = self
            .tray_tip(index)
            .map(|(name, description)| (name.into(), description.into()))
            .or_else(|| indicator_tip(kind, content))
        else {
            return;
        };

        if self
            .tip
            .shown
            .as_ref()
            .is_some_and(|tip| tip.name != name || tip.description != description)
        {
            self.tip.shown = Some(Tip { name, description });

            if let Some(popup) = &mut self.popup {
                popup.dirty = true;
            }
        }
    }

    /// Opens the tooltip of the hovered tile when no other rail popup is open.
    fn show_tip(
        &mut self,
        content: &Content,
        desktop: &crate::session::desktop::Desktop,
        previews: bool,
    ) {
        let Some(index) = self.tip.hover.filter(|_| self.detail.is_none()) else {
            return;
        };

        let Some(rail) = &self.rail else { return };
        let Some(widget) = rail.widgets.get(index) else {
            self.tip.hover = None;
            return;
        };

        if let Some((name, description)) = self
            .tray_tip(index)
            .map(|(name, description)| (name.into(), description.into()))
            .or_else(|| indicator_tip(widget.kind, content))
            && (!name.trim().is_empty() || !description.trim().is_empty())
        {
            self.tip.shown = Some(Tip { name, description });
            self.detail = Some(Detail::AppTip(index));
            return;
        }

        let Some(app) = rail.app_at(index) else {
            return;
        };

        let running = matches!(widget.kind, Kind::Dock(windows) if windows.count > 0);

        if previews && running {
            let windows = desktop.app_windows(&app.ids);

            if !windows.is_empty() {
                self.previews = Some(crate::rail::previews::Previews::new(
                    app.key.clone(),
                    windows,
                ));
                self.detail = Some(Detail::Previews(index));
                return;
            }
        }

        // An idle dock app has nothing to say; only a running app shows its title.
        if !running {
            return;
        }

        self.tip.shown = Some(Tip {
            name: app.name.clone(),
            description: String::new(),
        });
        self.detail = Some(Detail::AppTip(index));
    }
}

impl State {
    /// Runs after pointer dispatch, including leave and enter across surfaces.
    pub fn preview_hover_deadline(&mut self, monotonic_now_ns: u64) -> Option<u64> {
        let pointer = self.seat.pointer_focus();
        let position = self.seat.position();
        let mut next = None;
        let mut restore_rail_hover = false;

        for (output, screen) in self.screens.iter_mut() {
            let Some(Detail::Previews(anchor)) = screen.detail else {
                continue;
            };

            let hovered = pointer.is_some_and(|pointer| {
                pointer.output == output && screen.preview_hovered(pointer, position, anchor)
            });
            let Some(previews) = screen.previews.as_mut() else {
                continue;
            };

            if hovered {
                previews.dismiss_at_monotonic_ns = None;
                continue;
            }

            let expiry = *previews.dismiss_at_monotonic_ns.get_or_insert_with(|| {
                monotonic_now_ns + PREVIEW_GRACE_NS / u64::from(stilra_os::time::scale())
            });

            if expiry <= monotonic_now_ns {
                screen.tip_hovered(None);
                screen.close_tip();
                restore_rail_hover |= pointer.is_some_and(|key| key.output == output && !key.popup);
            } else {
                next = Some(next.map_or(expiry, |earliest: u64| earliest.min(expiry)));
            }
        }

        if restore_rail_hover {
            self.hover(Some(position));
        }

        next
    }

    /// Starts or cancels the tooltip timer after hover changes.
    pub fn arm_tooltip(&mut self, timer: &Timeout) -> io::Result<()> {
        let mut changed = false;

        for (_, screen) in self.screens.iter_mut() {
            changed |= std::mem::take(&mut screen.tip.arm);
        }

        if !changed {
            return Ok(());
        }

        if self
            .screens
            .iter()
            .any(|(_, screen)| screen.tip.hover.is_some())
        {
            timer.reset(DELAY / stilra_os::time::scale())
        } else {
            timer.cancel()
        }
    }

    /// The tooltip delay passed.
    pub fn show_tooltips(&mut self, content: &Content) {
        for (_, screen) in self.screens.iter_mut() {
            screen.show_tip(
                content,
                &self.desktop,
                self.panel
                    .as_ref()
                    .is_some_and(|panel| panel.version() >= REQ_PREVIEW_SINCE),
            );
        }
    }
}

fn indicator_tip(kind: Kind, content: &Content) -> Option<(String, String)> {
    let (name, description) = match kind {
        Kind::Clock if content.config.tray && crate::rail::tray::has_entries(content) => {
            return Some((
                "Calendar · Right-click for tray".into(),
                content.clock.full_date.clone(),
            ));
        }
        Kind::Clock => ("Calendar", content.clock.full_date.as_str()),
        Kind::ZeroTier { running, .. } => ("ZeroTier", if running { "Running" } else { "Off" }),
        Kind::Layout(layout) => {
            return Some(("Keyboard layout".into(), layout.as_str().into()));
        }
        Kind::Status(indicator) if indicator.icon == IconKind::MicrophoneOff => {
            ("Microphone muted", "Click to unmute")
        }
        Kind::Status(indicator) if indicator.icon == IconKind::ChevronRight => {
            ("Quick Settings", "Open system controls")
        }
        Kind::Status(indicator) => {
            let control = Control::from_icon(indicator.icon)?;

            if control == Control::Media {
                return None;
            }

            let (name, description) = control.description(content.services.view());

            if control == Control::Battery
                && let Some(battery) = content.services.system.battery()
            {
                return Some((
                    name.into(),
                    crate::dashboard::popup::battery_power_name(battery).into(),
                ));
            }

            if indicator.icon == IconKind::VolumeMute {
                return Some((name.into(), "Muted".into()));
            }

            if let Some(percent) = indicator.percent {
                return Some((name.into(), format!("{percent}%")));
            }

            (name, description)
        }
        _ => return None,
    };

    Some((name.into(), description.into()))
}

#[cfg(test)]
mod tests;
