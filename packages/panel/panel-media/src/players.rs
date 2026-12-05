use crate::{Playback, Player, Transport};
use std::io;
use stilra_dbus::{Connection, Message, Service};

/// Panel view of MPRIS players, with local artwork and selection policy.
#[derive(Default)]
pub struct Players(stilra_mpris::Players);

impl Players {
    pub(crate) fn attach(bus: &mut Connection) -> io::Result<Self> {
        stilra_mpris::Players::builder()
            .artwork_filter(|url| url.starts_with("file://"))
            .attach(bus)
            .map(Self)
    }

    /// Players with a property snapshot, ordered by bus name.
    pub fn all(&self) -> impl Iterator<Item = &Player> {
        self.0.all()
    }

    /// Prefers a playing player, then a paused one, then any.
    pub fn active(&self) -> Option<&Player> {
        self.all()
            .find(|player| player.playback == Playback::Playing)
            .or_else(|| {
                self.all()
                    .find(|player| player.playback == Playback::Paused)
            })
            .or_else(|| self.all().next())
    }

    pub(crate) fn command(&self, bus: &mut Connection, command: Transport) -> io::Result<()> {
        let player = self.active().ok_or(io::ErrorKind::NotConnected)?;

        self.0.transport(bus, &player.name, command)
    }

    pub(crate) fn dispatch(
        &mut self,
        bus: &mut Connection,
        message: &mut Message,
    ) -> io::Result<bool> {
        self.0.on_message(bus, message)
    }
}
