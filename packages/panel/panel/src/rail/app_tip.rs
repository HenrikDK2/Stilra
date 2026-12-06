//! Rail tooltips after a short hover.

use crate::{
    Content, Screen, State,
    popup::{Control, Detail},
    widgets::Kind,
};

use std::{io, time::Duration};
use stilra_app::Timeout;
use stilra_panel_protocol::panel::wm_panel_v1::REQ_PREVIEW_SINCE;
use stilra_raster::IconKind;
use stilra_ui::widgets::Tooltip;
use wayland_client::Proxy;

/// Hover time before the tooltip opens.
const DELAY: Duration = Duration::from_millis(500);

pub struct Tip {
    name: String,
    description: String,
}

impl Tip {
    pub fn widget(&self) -> Tooltip<'_> {
        Tooltip::new(&self.name)
            .detail(&self.description)
            .style(crate::text::Style::Workspace)
    }
}

impl Screen {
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
                            | Kind::Clock
                    )
                })
            })
            .filter(|_| self.app_menu.is_none());

        if self.tip_hover == tile {
            return;
        }

        self.tip_hover = tile;
        self.tip_arm = true;
        self.close_tip();
    }

    pub fn close_tip(&mut self) {
        if matches!(self.detail, Some(Detail::AppTip(_) | Detail::Previews(_))) {
            self.detail = None;
        }

        self.tip = None;
        self.previews = None;
    }

    /// Opens the tooltip of the hovered tile when no other rail popup is open.
    fn show_tip(&mut self, content: &Content, desktop: &crate::desktop::Desktop, previews: bool) {
        let Some(index) = self.tip_hover.filter(|_| self.detail.is_none()) else {
            return;
        };

        let Some(rail) = &self.rail else { return };

        if let Some((name, description)) = self
            .tray_tip(index)
            .map(|(name, description)| (name.into(), description.into()))
            .or_else(|| indicator_tip(rail.widgets[index].kind, content))
        {
            self.tip = Some(Tip { name, description });
            self.detail = Some(Detail::AppTip(index));
            return;
        }

        let Some(app) = rail.app_at(index) else {
            return;
        };

        let running = matches!(rail.widgets[index].kind, Kind::Dock(windows) if windows.count > 0);

        if previews && running {
            let windows = desktop.app_windows(&app.ids);

            if !windows.is_empty() {
                self.previews = Some(crate::previews::Previews::new(app.key.clone(), windows));
                self.detail = Some(Detail::Previews(index));
                return;
            }
        }

        self.tip = Some(Tip {
            name: app.name.clone(),
            description: if running {
                String::new()
            } else {
                "Not running".into()
            },
        });
        self.detail = Some(Detail::AppTip(index));
    }
}

impl State {
    /// Starts or cancels the tooltip timer after hover changes.
    pub fn arm_tooltip(&mut self, timer: &Timeout) -> io::Result<()> {
        for (_, screen) in self.screens.iter_mut() {
            if !std::mem::take(&mut screen.tip_arm) {
                continue;
            }

            if screen.tip_hover.is_some() {
                timer.reset(DELAY / stilra_os::time::scale())?;
            } else {
                timer.cancel()?;
            }
        }

        Ok(())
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
        Kind::Clock => ("Calendar", content.clock.full_date.as_str()),
        Kind::Layout(layout) => {
            return Some(("Keyboard layout".into(), layout.as_str().into()));
        }
        Kind::Status(indicator) if indicator.icon == IconKind::ChevronRight => {
            ("Quick Settings", "Open system controls")
        }
        Kind::Status(indicator) => {
            let (name, description) =
                Control::from_icon(indicator.icon)?.description(&content.services);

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
