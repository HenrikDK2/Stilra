use crate::{Change, System, objects::Objects};
use std::io;

const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";

pub struct Bluetooth<'a> {
    pub adapter: &'a str,
    pub powered: bool,
    objects: &'a Objects,
}

impl Bluetooth<'_> {
    pub fn connected_devices(&self) -> impl Iterator<Item = &str> {
        self.objects
            .all(DEVICE)
            .filter(|(_, p)| {
                p.flag("Connected") == Some(true) && p.string("Adapter") == Some(self.adapter)
            })
            .filter_map(|(_, p)| p.string("Alias").or_else(|| p.string("Name")))
    }
}

impl System {
    pub fn bluetooth(&self) -> Option<Bluetooth<'_>> {
        let objects = self.objects(Change::Bluetooth);
        let (adapter, props) = objects.all(ADAPTER).next()?;
        Some(Bluetooth {
            adapter,
            powered: props.flag("Powered")?,
            objects,
        })
    }

    pub fn toggle_bluetooth(&mut self) -> io::Result<()> {
        let state = self.bluetooth().ok_or_else(crate::unavailable)?;
        let path = state.adapter.to_owned();
        let powered = !state.powered;
        self.set_bool(Change::Bluetooth, &path, ADAPTER, "Powered", powered)
    }
}
