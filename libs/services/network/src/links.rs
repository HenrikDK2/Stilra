//! Connection transitions in wire order. The manager's StateChanged signals carry
//! causes that aren't present in the active connection's State property.
use super::{ACTIVE, DEVICE, NM, Network, ROOT, WIFI, WIRED};
use stilra_dbus::{
    Message, Value,
    object_manager::{ObjectChange, Objects, Properties},
};

const VPN: &str = "org.freedesktop.NetworkManager.VPN.Connection";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Link {
    Vpn,
    Internet,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Connectivity {
    Disabled,
    Connecting,
    Offline,
    Online,
}

#[derive(Debug)]
pub enum LinkEvent {
    Reset,
    /// End of initial snapshot, including signals queued during GetManagedObjects.
    Ready,
    Connectivity {
        state: Connectivity,
        wireless: bool,
    },
    Active {
        path: String,
        link: Link,
        connected: bool,
    },
    Removed(String),
    Manual(Link, Option<String>),
    Failed(Link),
}

impl Network {
    /// Changes from the most recent dispatch, reset on the next message.
    pub fn link_events(&self) -> &[LinkEvent] {
        &self.links
    }

    pub(super) fn link_signal(&self, msg: &Message) -> Option<LinkEvent> {
        let path = msg.path.as_deref()?;
        let objects = self.mirror.objects();
        let interface = msg.interface.as_deref()?;
        let member = msg.member.as_deref()?;

        match (interface, member, msg.body.as_slice()) {
            (ACTIVE, "StateChanged", [Value::U32(state), Value::U32(reason)]) => {
                let link = kind(objects.get(path, ACTIVE)?, &self.profiles)?;
                // NM_ACTIVE_CONNECTION_STATE_REASON_USER_DISCONNECTED / CONNECTION_REMOVED.
                if matches!(state, 3 | 4) && matches!(reason, 2 | 11) {
                    return Some(LinkEvent::Manual(link, Some(path.into())));
                }
                activation(path, link, *state)
            }
            (VPN, "VpnStateChanged", [Value::U32(6 | 7), Value::U32(2 | 11)]) => {
                Some(LinkEvent::Manual(Link::Vpn, Some(path.into())))
            }
            (DEVICE, "StateChanged", [Value::U32(state), _, Value::U32(reason)])
                if objects.get(path, WIFI).is_some() || objects.get(path, WIRED).is_some() =>
            {
                // Sleeping, connection removed, user request, or replacement activation.
                if matches!(state, 10..=30 | 110 | 120) && matches!(reason, 37..=39 | 60) {
                    Some(LinkEvent::Manual(Link::Internet, None))
                } else {
                    (*state == 120).then_some(LinkEvent::Failed(Link::Internet))
                }
            }
            _ => None,
        }
    }
}

pub(super) fn subscribe(bus: &mut stilra_dbus::Connection) -> std::io::Result<()> {
    for (interface, member) in [
        (ACTIVE, "StateChanged"),
        (DEVICE, "StateChanged"),
        (VPN, "VpnStateChanged"),
    ] {
        stilra_dbus::Proxy::new("", interface).watch_signal(bus, member, Some(NM))?;
    }
    Ok(())
}

pub(super) fn observation(
    change: &ObjectChange<'_>,
    objects: &Objects,
    profiles: &Objects,
) -> Option<LinkEvent> {
    let path = match change {
        ObjectChange::Added(path)
        | ObjectChange::Properties {
            path,
            interface: ACTIVE | NM,
            ..
        } => *path,
        ObjectChange::Removed(path) if objects.get(path, ACTIVE).is_none() => {
            return Some(LinkEvent::Removed((*path).into()));
        }
        _ => return None,
    };
    if path == ROOT {
        let props = objects.get(ROOT, NM)?;
        let state = match props.number("State")? {
            _ if props.flag("NetworkingEnabled") == Some(false) => Connectivity::Disabled,
            10 => Connectivity::Disabled,
            40 => Connectivity::Connecting,
            70 if !matches!(props.number("Connectivity"), Some(1..=3)) => Connectivity::Online,
            20 | 30 | 50 | 60 | 70 => Connectivity::Offline,
            _ => return None,
        };
        return Some(LinkEvent::Connectivity {
            state,
            wireless: props.flag("WirelessEnabled")?,
        });
    }
    let active = objects.get(path, ACTIVE)?;
    activation(path, kind(active, profiles)?, active.number("State")?)
}

fn activation(path: &str, link: Link, state: u32) -> Option<LinkEvent> {
    match state {
        1 | 2 => Some(LinkEvent::Active {
            path: path.into(),
            link,
            connected: state == 2,
        }),
        3 | 4 => Some(LinkEvent::Removed(path.into())),
        _ => None,
    }
}

fn kind(active: &Properties, profiles: &Objects) -> Option<Link> {
    if active.flag("Vpn") == Some(true) {
        return Some(Link::Vpn);
    }
    let name = active.string("Type").or_else(|| {
        profiles
            .get(active.string("Connection")?, "connection")?
            .string("type")
    })?;
    match name {
        "vpn" | "wireguard" => Some(Link::Vpn),
        "802-11-wireless" | "802-3-ethernet" => Some(Link::Internet),
        _ => None,
    }
}
