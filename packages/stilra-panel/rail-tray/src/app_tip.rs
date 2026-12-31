//! Rail tooltips after a short hover.

use crate::widgets::{Kind, Rail};
use panel_dashboard::{Control, RAIL_WIDTH, battery_power_name};
use panel_session::{Config, Services};
use std::time::Duration;
use stilra_app::ClockReading;
use stilra_raster::IconKind;
use stilra_ui::{Rect, widgets::Tooltip};

/// Hover time before the tooltip opens.
pub const DELAY: Duration = Duration::from_millis(500);

pub const PREVIEW_GRACE_NS: u64 = 300_000_000;

pub struct Tip {
    pub name: String,
    pub description: String,
}

#[derive(Default)]
pub struct TipState {
    /// App tile under the pointer, waiting for the tooltip delay.
    pub hover: Option<usize>,
    /// The tooltip timer must be restarted or cancelled.
    pub arm: bool,
    pub shown: Option<Tip>,
}

impl Tip {
    #[inline]
    pub fn widget(&self) -> Tooltip<'_> {
        Tooltip::new(&self.name).detail(&self.description)
    }
}

/// Returns `true` when `position` lies inside the rail tile's hit corridor extending to the popup.
#[inline]
pub fn preview_corridor_contains(rail: Option<&Rail>, anchor: usize, position: (f64, f64)) -> bool {
    let Some(tile) = rail.and_then(|rail| rail.widgets.get(anchor)) else {
        return false;
    };

    // Extend the tile's hit area toward the popup across the blank rail margin.
    let corridor = Rect::from_edges(tile.rect.x, tile.rect.y, RAIL_WIDTH, tile.rect.bottom());

    !tile.invisible() && corridor.contains(position.0.floor() as i32, position.1.floor() as i32)
}

/// Returns `true` when widget `kind` supports a rail hover tooltip or preview.
#[inline]
pub fn is_tip_widget(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Dock(_)
            | Kind::Tray(_)
            | Kind::Status(_)
            | Kind::Layout(_)
            | Kind::ZeroTier { .. }
            | Kind::Clock
    )
}

pub fn indicator_tip(
    kind: Kind,
    config: &Config,
    services: &Services,
    clock: &ClockReading,
) -> Option<(String, String)> {
    let (name, description) = match kind {
        Kind::Clock if config.tray && crate::tray::has_entries(services.tray.as_ref(), config) => {
            return Some((
                "Calendar · Right-click for tray".into(),
                clock.full_date.clone(),
            ));
        }
        Kind::Clock => ("Calendar", clock.full_date.as_str()),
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

            let (name, description) = control.description(services.view());

            if control == Control::Battery
                && let Some(battery) = services.system.battery()
            {
                return Some((name.into(), battery_power_name(battery).into()));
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
