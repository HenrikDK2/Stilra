//! Rail tooltips after a short hover.

use crate::{
    Content, Screen, State,
    popup::{Control, Detail},
    widgets::Kind,
};

use std::{io, time::Duration};
use stilra_app::Timeout;
use stilra_raster::IconKind;

/// Hover time before the tooltip opens.
const DELAY: Duration = Duration::from_millis(500);

pub struct Tip {
    pub name: String,
    pub windows: usize,
    pub description: Option<String>,
}

impl Tip {
    /// Popup size.
    pub fn size(&self) -> (i32, i32) {
        let characters = self.name.chars().count().max(
            self.description
                .as_ref()
                .map_or(11, |text| text.chars().count()),
        ) as i32;

        ((characters * 8 + 28).clamp(120, 300), 52)
    }

    /// Second line of the tooltip.
    pub fn count_text(&self) -> String {
        if let Some(description) = &self.description {
            return description.clone();
        }

        match self.windows {
            0 => "Not running".to_string(),
            1 => "1 window".to_string(),
            many => format!("{many} windows"),
        }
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
        if matches!(self.detail, Some(Detail::AppTip(_))) {
            self.detail = None;
        }

        self.tip = None;
    }

    /// Opens the tooltip of the hovered tile when no other rail popup is open.
    fn show_tip(&mut self, content: &Content) {
        let Some(index) = self.tip_hover.filter(|_| self.detail.is_none()) else {
            return;
        };

        let Some(rail) = &self.rail else { return };

        if let Some((name, description)) = self
            .tray_tip(index)
            .map(|(name, description)| (name.into(), description.into()))
            .or_else(|| indicator_tip(rail.widgets[index].kind, content))
        {
            self.tip = Some(Tip {
                name,
                description: Some(description),
                windows: 0,
            });
            self.detail = Some(Detail::AppTip(index));
            return;
        }

        let Some(app) = rail.app_at(index) else {
            return;
        };

        let windows = match rail.widgets[index].kind {
            Kind::Dock(windows) => windows.count,
            _ => 0,
        };

        self.tip = Some(Tip {
            name: app.name.clone(),
            windows,
            description: None,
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
            screen.show_tip(content);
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
