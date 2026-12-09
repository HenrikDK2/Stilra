use super::Services;
use crate::providers::{Indicator, Status};
use panel_media::{Playback, VolumeRounding, volume_percent};
use panel_system::brightness::Brightness;
use panel_system::network::VpnState;
use stilra_raster::IconKind::*;

fn indicator(icon: stilra_raster::IconKind, available: bool) -> Indicator {
    Indicator {
        icon,
        available,
        badge: None,
        percent: None,
    }
}

/// One glyph for all profiles: connected beats connecting beats off; None without profiles.
fn vpn_indicator(profiles: impl Iterator<Item = VpnState>) -> Option<Indicator> {
    let state = profiles.max_by_key(|state| match state {
        VpnState::Off => 0,
        VpnState::Connecting => 1,
        VpnState::On => 2,
    })?;

    Some(match state {
        VpnState::Off => indicator(VpnOff, false),
        VpnState::Connecting => indicator(VpnConnecting, true),
        VpnState::On => indicator(Vpn, true),
    })
}

/// The default source's Pulse index while it is muted and the server is ready.
pub(super) fn muted_source(audio: &panel_media::Audio) -> Option<u32> {
    audio
        .default_source()
        .filter(|source| audio.available && source.muted)
        .map(|source| source.index)
}

impl Services {
    /// Glyph of the VPN card header; the off glyph while no profile exists.
    pub fn vpn_glyph(&self) -> stilra_raster::IconKind {
        self.system
            .network()
            .and_then(|network| vpn_indicator(network.vpns().map(|vpn| vpn.state)))
            .map_or(VpnOff, |item| item.icon)
    }
}

impl Status for Services {
    fn muted_source(&self) -> Option<u32> {
        muted_source(self.media.audio())
    }

    fn indicators(&self) -> [Option<Indicator>; 10] {
        let network = self.system.network();
        let notifications = self.media.notifications();
        let wifi = network
            .as_ref()
            .filter(|network| network.has_wifi_device)
            .map(|network| {
                let icon = network
                    .active_wifi()
                    .filter(|_| network.wifi_enabled)
                    .map_or(WifiOff, |point| Wifi(point.strength.min(100).div_ceil(34)));
                indicator(icon, network.wifi_enabled)
            });
        let ethernet = network
            .as_ref()
            .and_then(|network| network.ethernet_connected)
            .map(|connected| indicator(if connected { Ethernet } else { EthernetOff }, connected));
        let vpn = network
            .as_ref()
            .and_then(|network| vpn_indicator(network.vpns().map(|vpn| vpn.state)));
        let audio = self.media.audio();
        let volume = audio
            .default_sink()
            .filter(|_| audio.available)
            .map(|sink| {
                let level = sink.volume.iter().copied().max().unwrap_or_default();
                let percent = volume_percent(level, VolumeRounding::Down);

                let icon = if sink.muted || level == 0 {
                    VolumeMute
                } else if level < 32768 {
                    VolumeLow
                } else {
                    VolumeHigh
                };
                Indicator {
                    percent: Some(percent.min(u32::from(u16::MAX)) as u16),
                    ..indicator(icon, !sink.muted)
                }
            });
        let bell = notifications.available().then(|| {
            let count = notifications
                .history()
                .iter()
                .filter(|item| !item.handled())
                .count() as u16;
            Indicator {
                icon: if notifications.dnd() {
                    DoNotDisturb
                } else {
                    Bell
                },
                available: true,
                badge: (count > 0).then_some(count),
                percent: None,
            }
        });

        [
            wifi,
            ethernet,
            vpn,
            self.system
                .bluetooth()
                .map(|adapter| indicator(Bluetooth, adapter.powered)),
            volume,
            match self.system.brightness(false) {
                Brightness::Percent(level) => Some(Indicator {
                    percent: Some(level.into()),
                    ..indicator(stilra_raster::IconKind::Brightness, true)
                }),
                _ => None,
            },
            bell,
            battery_indicator(self),
            self.media.players().active().map(|player| {
                indicator(
                    if player.playback == Playback::Playing {
                        Pause
                    } else {
                        Play
                    },
                    true,
                )
            }),
            Some(indicator(ChevronRight, true)),
        ]
    }
}

fn battery_indicator(services: &crate::services::Services) -> Option<Indicator> {
    services
        .system
        .battery()
        .map(|battery| indicator(crate::popup::battery_glyph(battery), true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vpn_states_read_distinctly() {
        let read = |states: &[VpnState]| vpn_indicator(states.iter().copied()).unwrap();
        let off = read(&[VpnState::Off]);
        let connecting = read(&[VpnState::Off, VpnState::Connecting]);
        let on = read(&[VpnState::Connecting, VpnState::On]);

        assert!(vpn_indicator(std::iter::empty()).is_none());
        assert!(off != connecting && connecting != on && off != on);
        assert!(!off.available && connecting.available && on.available);
    }
}
