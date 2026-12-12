use crate::{HISTORY_INTERFACE, HISTORY_NAME, HISTORY_PATH, Notifications};
use std::io;
use stilra_dbus::{Connection, Kind, Message, NameWatch, Value};

/// Panel-side history snapshot, read from the private `HISTORY_NAME` the desktop daemon owns.
pub struct Client {
    watch: NameWatch,
    snapshot: Notifications,
    pending: Option<u32>,
    dirty: bool,
}

impl Client {
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        bus.add_match(concat!(
            "type='signal',interface='org.stilra.Notifications',",
            "member='Changed',path='/org/stilra/Notifications'",
        ))?;
        Ok(Self {
            watch: NameWatch::name(bus, HISTORY_NAME)?,
            snapshot: Notifications::default(),
            pending: None,
            dirty: false,
        })
    }

    pub fn snapshot(&self) -> &Notifications {
        &self.snapshot
    }

    /// Consumes decoded strings and images in a matching history reply.
    pub fn dispatch(&mut self, bus: &mut Connection, message: &mut Message) -> io::Result<bool> {
        if self.watch.handle(bus, message)?.is_some() {
            self.pending = None;
            self.dirty = true;
            self.snapshot = Notifications::default();
            self.refresh(bus)?;
            return Ok(true);
        }

        if message.sender.as_deref() != self.watch.owner(HISTORY_NAME) {
            return Ok(false);
        }

        if message.kind == Kind::Signal
            && message.interface.as_deref() == Some(HISTORY_INTERFACE)
            && message.path.as_deref() == Some(HISTORY_PATH)
            && message.member.as_deref() == Some("Changed")
        {
            self.dirty = true;
            self.refresh(bus)?;
        } else if self.pending.is_some() && message.reply_serial == self.pending {
            self.pending = None;
            self.snapshot = Notifications::from_snapshot(&mut message.body).unwrap_or_default();
            self.refresh(bus)?;
            return Ok(true);
        }

        Ok(false)
    }

    fn refresh(&mut self, bus: &mut Connection) -> io::Result<()> {
        if self.pending.is_none()
            && std::mem::take(&mut self.dirty)
            && self.watch.owner(HISTORY_NAME).is_some()
        {
            self.pending = Some(bus.send(Message::call(
                HISTORY_NAME,
                HISTORY_PATH,
                HISTORY_INTERFACE,
                "Snapshot",
                vec![],
            ))?);
        }

        Ok(())
    }

    pub fn command(
        &mut self,
        bus: &mut Connection,
        member: &str,
        body: Vec<Value>,
    ) -> io::Result<()> {
        if self.snapshot.available() && self.watch.owner(HISTORY_NAME).is_some() {
            let mut message =
                Message::call(HISTORY_NAME, HISTORY_PATH, HISTORY_INTERFACE, member, body);
            message.flags = 1;
            bus.send(message)?;
        }

        Ok(())
    }
}
