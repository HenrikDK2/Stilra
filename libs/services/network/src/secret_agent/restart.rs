use std::{
    io,
    time::{Duration, Instant},
};

use stilra_dbus::{Kind, Message, Value, object_manager::Objects};

use crate::{ACTIVE, NM, ROOT};

use super::{Get, KEYRING_TIMEOUT_NS, SecretAgent, Secrets, openvpn, profile};

pub(super) struct Activation {
    path: String,
    device: String,
    specific: String,
}

pub(super) struct VpnCancel {
    pub path: String,
    serial: u32,
    deactivating: bool,
    expires: Instant,
}

impl Activation {
    pub fn find(objects: Value, profile_path: &str, setting: &str) -> Option<Self> {
        let Value::Array(_, entries) = objects else {
            return None;
        };

        let mut objects = Objects::default();

        for entry in entries {
            if let Value::Entry(path, interfaces) = entry
                && let Value::Path(path) = *path
            {
                objects.added(path, *interfaces);
            }
        }

        let mut matching = objects.all(ACTIVE).filter(|(_, active)| {
            active.string("Connection") == Some(profile_path) && active.number("State") == Some(1)
        });
        let (path, active) = matching.next()?;

        if matching.next().is_some() {
            return None;
        }

        let device = if setting == profile::VPN {
            "/"
        } else {
            active.paths("Devices").next()?
        };

        Some(Self {
            path: path.into(),
            device: device.into(),
            specific: active.string("SpecificObject").unwrap_or("/").into(),
        })
    }
}

pub(super) struct Restart {
    activation: Option<Activation>,
    serial: u32,
    uuid: String,
    path: String,
    setting: String,
    identity: Option<String>,
    values: Secrets,
    expires: Instant,
}

impl Restart {
    pub fn new(
        activation: Activation,
        uuid: String,
        path: String,
        setting: String,
        identity: Option<String>,
        mut values: Secrets,
    ) -> Self {
        values.remove(openvpn::RESPONSE);
        Self {
            activation: Some(activation),
            serial: 0,
            uuid,
            path,
            setting,
            identity,
            values,
            expires: Instant::now() + Duration::from_nanos(KEYRING_TIMEOUT_NS),
        }
    }
}

impl SecretAgent {
    pub(super) fn query_activations(&mut self) -> io::Result<u32> {
        self.bus.send(Message::call(
            self.service(),
            "/org/freedesktop",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            vec![],
        ))
    }

    pub(super) fn cancel_vpn_activation(&mut self, path: String) -> io::Result<()> {
        self.restarts.retain(|restart| restart.path != path);
        let serial = self.query_activations()?;
        self.vpn_cancels.push(VpnCancel {
            path,
            serial,
            deactivating: false,
            expires: Instant::now() + Duration::from_nanos(KEYRING_TIMEOUT_NS),
        });

        self.arm_restart_timer()
    }

    pub(super) fn vpn_cancel_reply(&mut self, reply: &mut Message) -> io::Result<bool> {
        if !matches!(reply.kind, Kind::Return | Kind::Error) || reply.sender != self.owner {
            return Ok(false);
        }

        let Some(index) = self
            .vpn_cancels
            .iter()
            .position(|cancel| reply.reply_serial == Some(cancel.serial))
        else {
            return Ok(false);
        };

        let service = self.service().to_owned();
        let cancel = &mut self.vpn_cancels[index];

        if !cancel.deactivating
            && reply.kind == Kind::Return
            && let Some(activation) = reply
                .body
                .pop()
                .and_then(|objects| Activation::find(objects, &cancel.path, profile::VPN))
        {
            cancel.serial = self.bus.send(deactivate(&service, activation.path))?;
            cancel.deactivating = true;
        } else {
            self.vpn_cancels.remove(index);
            self.arm_restart_timer()?;
        }

        Ok(true)
    }

    pub(super) fn restart_activation(&mut self, mut restart: Restart) -> io::Result<()> {
        let activation = restart
            .activation
            .as_ref()
            .expect("a new restart holds its activation");
        restart.serial = self
            .bus
            .send(deactivate(self.service(), activation.path.clone()))?;
        self.restarts.push(restart);

        self.arm_restart_timer()
    }

    pub(super) fn restart_reply(&mut self, reply: &Message) -> io::Result<bool> {
        if !matches!(reply.kind, Kind::Return | Kind::Error) || reply.sender != self.owner {
            return Ok(false);
        }

        let Some(index) = self
            .restarts
            .iter()
            .position(|restart| reply.reply_serial == Some(restart.serial))
        else {
            return Ok(false);
        };

        let service = self.service().to_owned();
        let restart = &mut self.restarts[index];
        let already_inactive = restart.activation.is_some()
            && reply.error_name.as_deref()
                == Some("org.freedesktop.NetworkManager.ConnectionNotActive");

        if reply.kind == Kind::Error && !already_inactive {
            self.restarts.remove(index);
            self.arm_restart_timer()?;
        } else if let Some(activation) = restart.activation.take() {
            restart.serial = self.bus.send(Message::call(
                &service,
                ROOT,
                NM,
                "ActivateConnection",
                vec![
                    Value::Path(restart.path.clone()),
                    Value::Path(activation.device),
                    Value::Path(activation.specific),
                ],
            ))?;
        }

        Ok(true)
    }

    pub(super) fn restarted_secrets(
        &mut self,
        get: &Get,
        uuid: &str,
    ) -> io::Result<Option<Secrets>> {
        if get.fresh {
            return Ok(None);
        }

        let now = Instant::now();
        let Some(index) = self.restarts.iter().position(|restart| {
            restart.activation.is_none()
                && restart.uuid == uuid
                && restart.path == get.path
                && restart.setting == get.setting
                && restart.identity == get.identity
                && restart.expires > now
        }) else {
            return Ok(None);
        };

        let restart = self.restarts.remove(index);
        self.arm_restart_timer()?;

        Ok(Some(restart.values))
    }

    pub(super) fn clear_restart(&mut self) -> io::Result<()> {
        self.restarts.clear();
        self.vpn_cancels.clear();

        self.arm_restart_timer()
    }

    pub(super) fn expire_restarts(&mut self) -> io::Result<()> {
        let now = Instant::now();
        self.restarts.retain(|restart| restart.expires > now);
        self.vpn_cancels.retain(|cancel| cancel.expires > now);

        self.arm_restart_timer()
    }

    fn arm_restart_timer(&self) -> io::Result<()> {
        let now = Instant::now();
        let next = self
            .restarts
            .iter()
            .map(|restart| restart.expires)
            .chain(self.vpn_cancels.iter().map(|cancel| cancel.expires))
            .min();

        self.restart_timer.set(next.map_or(0, |time| {
            time.saturating_duration_since(now).as_nanos().max(1) as u64
        }))
    }
}

fn deactivate(owner: &str, path: String) -> Message {
    Message::call(
        owner,
        ROOT,
        NM,
        "DeactivateConnection",
        vec![Value::Path(path)],
    )
}
