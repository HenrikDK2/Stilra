//! Dashboard row readings: the status indicator and the glyph shown without one.

use crate::popup::Control;

pub fn indicator(
    services: &crate::services::Services,
    indicators: &[Option<crate::providers::Indicator>],
    control: Control,
) -> Option<crate::providers::Indicator> {
    if control == Control::Brightness
        && let Some(level) = services.output_brightness()
    {
        return Some(crate::providers::Indicator {
            icon: stilra_raster::IconKind::Brightness,
            available: true,
            badge: None,
            percent: Some(level.into()),
        });
    }

    if control == Control::Microphone {
        let source = services.media.audio().default_source()?;
        let level = source.volume.iter().copied().max().unwrap_or(0);

        return Some(crate::providers::Indicator {
            icon: if source.muted {
                stilra_raster::IconKind::MicrophoneOff
            } else {
                stilra_raster::IconKind::Microphone
            },
            available: true,
            badge: None,
            percent: Some(
                panel_media::volume_percent(level, panel_media::VolumeRounding::Down).min(100)
                    as u16,
            ),
        });
    }

    indicators
        .iter()
        .flatten()
        .copied()
        .find(|item| Control::from_icon(item.icon) == Some(control))
}

pub fn fallback_icon(control: Control) -> stilra_raster::IconKind {
    use stilra_raster::IconKind;

    match control {
        Control::Wifi => IconKind::WifiOff,
        Control::Ethernet => IconKind::EthernetOff,
        Control::Vpn => IconKind::VpnOff,
        Control::Bluetooth => IconKind::Bluetooth,
        Control::Dnd => IconKind::DoNotDisturb,
        Control::NightLight => IconKind::Moon,
        Control::Volume => IconKind::VolumeMute,
        Control::Microphone => IconKind::Microphone,
        Control::Brightness => IconKind::Brightness,
        Control::Media => IconKind::Play,
        Control::Notifications => IconKind::Bell,
        Control::Battery => IconKind::Gear,
    }
}
