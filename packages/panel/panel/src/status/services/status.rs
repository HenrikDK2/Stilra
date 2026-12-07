use super::Services;
use crate::providers::{Indicator, Status};
use panel_media::{Playback, VolumeRounding, volume_percent};
use panel_system::brightness::Brightness;
use stilra_raster::IconKind::*;

impl Status for Services {
    fn indicators(&self) -> [Option<Indicator>; 10] {
        let indicator = |icon, available| Indicator {
            icon,
            available,
            badge: None,
            percent: None,
        };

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
        let vpn = network.as_ref().and_then(|network| {
            let mut profiles = network.vpns().peekable();
            profiles.peek()?;
            Some(indicator(Vpn, profiles.any(|vpn| vpn.active.is_some())))
        });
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
                .filter(|item| item.open)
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
            self.system.battery().map(|battery| {
                indicator(
                    Battery {
                        level: battery.percent.round().clamp(0., 100.) as u8,
                        charging: battery.charging,
                    },
                    true,
                )
            }),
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
