//! The tooltip of an app tile: its name and window count after a short hover.

use crate::{Screen, State, popup::Detail, widgets::Kind};
use std::{io, time::Duration};
use stilra_sys::event::Timer;

/// Hover time before the tooltip opens.
const DELAY: Duration = Duration::from_millis(500);

pub struct Tip {
    pub name: String,
    pub windows: usize,
}

impl Tip {
    /// Popup size including the notch.
    pub fn size(&self) -> (i32, i32) {
        let characters = self.name.chars().count().max(11) as i32;

        ((characters * 8 + 28).clamp(120, 300) + 12, 52)
    }

    /// Second line of the tooltip.
    pub fn count_text(&self) -> String {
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
            .filter(|&index| self.is_app_tile(index))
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
    fn show_tip(&mut self) {
        let Some(index) = self.tip_hover.filter(|_| self.detail.is_none()) else {
            return;
        };

        let Some(rail) = &self.rail else { return };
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
        });
        self.detail = Some(Detail::AppTip(index));
    }
}

impl State {
    /// Starts or cancels the tooltip timer after hover changes.
    pub fn arm_tooltip(&mut self, timer: &Timer) -> io::Result<()> {
        for screen in self.screens.values_mut() {
            if !std::mem::take(&mut screen.tip_arm) {
                continue;
            }

            let delay = match screen.tip_hover {
                Some(_) => DELAY / stilra_os::time::scale(),
                None => Duration::ZERO,
            };

            timer.set(delay.as_nanos() as u64)?;
        }

        Ok(())
    }

    /// The tooltip delay passed.
    pub fn show_tooltips(&mut self) {
        for screen in self.screens.values_mut() {
            screen.show_tip();
        }
    }
}
