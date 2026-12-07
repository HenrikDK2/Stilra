use crate::{HISTORY_INTERFACE, HISTORY_PATH, NAME, Notifications};
use std::io;
use stilra_dbus::{Connection, Kind, Message, NameWatch, Value};

/// Panel-side history snapshot. The standard name belongs to the desktop daemon.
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
            watch: NameWatch::name(bus, NAME)?,
            snapshot: Notifications::default(),
            pending: None,
            dirty: false,
        })
    }

    pub fn snapshot(&self) -> &Notifications {
        &self.snapshot
    }

    pub fn dispatch(&mut self, bus: &mut Connection, message: &Message) -> io::Result<bool> {
        if self.watch.handle(bus, message)?.is_some() {
            self.pending = None;
            self.dirty = true;
            self.snapshot = Notifications::default();
            self.refresh(bus)?;
            return Ok(true);
        }

        if message.sender.as_deref() != self.watch.owner(NAME) {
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
            self.snapshot = Notifications::from_snapshot(&message.body).unwrap_or_default();
            self.refresh(bus)?;
            return Ok(true);
        }

        Ok(false)
    }

    fn refresh(&mut self, bus: &mut Connection) -> io::Result<()> {
        if self.pending.is_none()
            && std::mem::take(&mut self.dirty)
            && let Some(owner) = self.watch.owner(NAME)
        {
            self.pending = Some(bus.send(Message::call(
                owner,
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
        if self.snapshot.available()
            && let Some(owner) = self.watch.owner(NAME)
        {
            let mut message = Message::call(owner, HISTORY_PATH, HISTORY_INTERFACE, member, body);
            message.flags = 1;
            bus.send(message)?;
        }

        Ok(())
    }
}
