use std::{
    io,
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

use super::{
    Command, Health, Snapshot,
    local::{Client, Local, Monitor},
    valid_id,
};

/// Serialize actions and polling away from the Wayland thread. A closed
/// mailbox (publish returns false) or dropping every sender ends the worker.
pub fn watch(
    mut publish: impl FnMut(Snapshot) -> bool + Send + 'static,
) -> io::Result<Sender<Command>> {
    let (sender, inbox) = mpsc::channel();
    thread::Builder::new()
        .name("panel-zerotier".into())
        .spawn(move || {
            let mut monitor = Monitor::default();
            let mut client = Local;
            let mut current = monitor.read(&mut client);
            if !publish(current.clone()) {
                return;
            }
            loop {
                let seconds = match current.health {
                    Health::Starting | Health::Stopping => 2,
                    _ if current.visible => 15,
                    _ => 60,
                };
                let next = match inbox.recv_timeout(Duration::from_secs(seconds)) {
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {
                        let update = monitor.read(&mut client);
                        if update == current {
                            continue;
                        }
                        update
                    }
                    Ok(action) => {
                        let Some(update) =
                            monitor.execute(&mut client, &current, action, &mut publish)
                        else {
                            return;
                        };
                        update
                    }
                };
                if !publish(next.clone()) {
                    return;
                }
                current = next;
                current.reply = None;
            }
        })?;
    Ok(sender)
}

impl Monitor {
    pub(super) fn execute(
        &mut self,
        client: &mut impl Client,
        current: &Snapshot,
        command: Command,
        publish: &mut impl FnMut(Snapshot) -> bool,
    ) -> Option<Snapshot> {
        let error = match &command {
            Command::Refresh => None,
            Command::Join(id) => {
                if !valid_id(id) {
                    Some("Enter all 16 hexadecimal digits.")
                } else if current.read_only
                    || !matches!(current.health, Health::Online | Health::Offline)
                {
                    Some("Check local ZeroTier access.")
                } else if client.run("zerotier-cli", &["join", id]).is_none() {
                    Some("Couldn’t join. Check ZeroTier access.")
                } else {
                    None
                }
            }
            Command::Start | Command::Stop => {
                let start = command == Command::Start;
                if let Some(unit) = self.unit {
                    let transition = if start {
                        Health::Starting
                    } else {
                        Health::Stopping
                    };
                    if !publish(Snapshot {
                        visible: true,
                        health: transition,
                        ..Snapshot::default()
                    }) {
                        return None;
                    }
                    let action = if start { "start" } else { "stop" };
                    if client
                        .run("systemctl", &["--system", "--no-pager", action, unit])
                        .is_some()
                    {
                        self.stopped = (!start).then_some(unit);
                        None
                    } else if start {
                        Some("Couldn’t start. Check permissions.")
                    } else {
                        Some("Couldn’t stop. Check permissions.")
                    }
                } else {
                    Some("ZeroTier is unavailable.")
                }
            }
        };
        let mut next = self.read(client);
        if let Some(error) = error {
            next.error = Some(error.into());
        }
        next.reply = Some(command);
        Some(next)
    }
}
