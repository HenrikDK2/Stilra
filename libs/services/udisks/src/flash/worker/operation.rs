use std::{
    collections::BTreeSet,
    fs::File,
    io::{self, Seek, SeekFrom},
    os::unix::fs::{FileTypeExt, MetadataExt},
};

use stilra_dbus::{Connection, Kind, Message, Value, object_manager::ObjectMirror};
use stilra_disk_image::Image;
use stilra_sys::fs::OPEN_EXCLUSIVE;

use crate::model::{BLOCK, DRIVE, FILESYSTEM};

use super::super::{
    Target,
    targets::{mounts, regular_file_fixture, targets},
};

pub(super) struct Operation {
    target: Target,
    image_size: u64,
    source_device: Option<u64>,
    pub(super) ejecting: bool,
    pub(super) writing: bool,
    pub(super) unplugged: bool,
    unmounted: BTreeSet<String>,
    method: &'static str,
    serial: Option<u32>,
}

impl Operation {
    pub(super) fn flash(target: Target, image: &Image) -> Self {
        Self {
            image_size: image.size(),
            source_device: Some(image.source_device()),
            ..Self::eject(target)
        }
        .for_flash()
    }

    fn for_flash(mut self) -> Self {
        self.ejecting = false;
        self
    }

    pub(super) fn eject(target: Target) -> Self {
        Self {
            target,
            image_size: 0,
            source_device: None,
            ejecting: true,
            writing: false,
            unplugged: false,
            unmounted: BTreeSet::new(),
            method: "",
            serial: None,
        }
    }

    pub(super) fn present(&self, mirror: &ObjectMirror) -> bool {
        let target = &self.target;
        let Some(drive) = mirror.properties(&target.drive, DRIVE) else {
            return false;
        };

        let Some(block) = mirror.properties(&target.block, BLOCK) else {
            return false;
        };

        mirror.generation() == target.generation
            && drive.flag("MediaAvailable") == Some(true)
            && drive.wide_number("TimeDetected").unwrap_or_default() == target.drive_since
            && drive.wide_number("TimeMediaDetected").unwrap_or_default() == target.media_since
            && block.wide_number("DeviceNumber") == Some(target.number)
            && block.string("Drive") == Some(&target.drive)
    }

    pub(super) fn accepts(&self, message: &Message, mirror: &ObjectMirror) -> bool {
        !self.writing
            && self.serial.is_some()
            && self.serial == message.reply_serial
            && (message.kind == Kind::Return && message.sender.as_deref() == mirror.owner()
                || message.kind == Kind::Error
                    && (message.sender.as_deref() == mirror.owner()
                        || message.sender.as_deref() == Some("org.freedesktop.DBus")))
    }

    pub(super) fn unmounting(&self) -> bool {
        self.method == "Unmount"
    }

    pub(super) fn advance(
        &mut self,
        bus: &mut Connection,
        mirror: &ObjectMirror,
    ) -> io::Result<()> {
        if !self.present(mirror) {
            return Err(io::Error::other("Target drive was unplugged"));
        }

        let owner = mirror
            .owner()
            .ok_or_else(|| io::Error::other("Disk service disconnected"))?;
        let objects = mirror.objects();
        let current = targets(objects, mirror.generation())?
            .into_iter()
            .find(|candidate| {
                self.target.same_drive(candidate)
                    && (self.ejecting || self.target.id == candidate.id)
            })
            .ok_or_else(|| io::Error::other("Target drive is no longer safe to use"))?;

        if current.size < self.image_size {
            return Err(io::Error::other("Drive is too small for this image"));
        }

        let members = || {
            objects
                .all(BLOCK)
                .filter(|(_, block)| block.string("Drive") == Some(&current.drive))
        };

        if self.source_device.is_some_and(|source| {
            members().any(|(_, block)| block.wide_number("DeviceNumber") == Some(source))
        }) {
            return Err(io::Error::other("The image is stored on the target drive"));
        }

        for (path, _) in members() {
            if !self.unmounted.contains(path)
                && mounts(objects, path).is_some_and(|paths| !paths.is_empty())
            {
                self.send(
                    bus,
                    stilra_dbus::Proxy::new(path, FILESYSTEM).call(
                        owner,
                        "Unmount",
                        vec![Value::dict_sv([])],
                    ),
                )?;
                self.unmounted.insert(path.to_owned());
                return Ok(());
            }
        }

        let call = if self.ejecting {
            let method = current
                .eject
                .ok_or_else(|| io::Error::other("This drive cannot be ejected safely"))?;
            stilra_dbus::Proxy::new(&current.drive, DRIVE).call(
                owner,
                method,
                vec![Value::dict_sv([])],
            )
        } else {
            stilra_dbus::Proxy::new(&current.block, BLOCK).call(
                owner,
                "OpenDevice",
                vec![
                    Value::String("rw".into()),
                    Value::dict_sv([("flags".into(), Value::I32(OPEN_EXCLUSIVE))]),
                ],
            )
        };

        self.send(bus, call)
    }

    fn send(&mut self, bus: &mut Connection, call: Message) -> io::Result<()> {
        // Keep only the step distinction required when its reply arrives.
        self.method = if call.member.as_deref() == Some("Unmount") {
            "Unmount"
        } else {
            ""
        };
        self.serial = Some(bus.send(call)?);

        Ok(())
    }

    pub(super) fn take_file(&self, message: Message, mirror: &ObjectMirror) -> io::Result<File> {
        if !self.present(mirror) {
            return Err(io::Error::other("Target drive was unplugged"));
        }

        let [Value::Fd(index)] = message.body.as_slice() else {
            return Err(io::Error::other(
                "Disk service returned no drive descriptor",
            ));
        };

        let descriptor = message
            .fds
            .get(*index as usize)
            .ok_or_else(|| io::Error::other("Disk service returned an invalid drive descriptor"))?;
        let mut file = File::from(descriptor.try_clone()?);
        let info = file.metadata()?;

        let matches = if self.target.number == 0 {
            regular_file_fixture() && info.is_file() && info.len() >= self.image_size
        } else {
            info.file_type().is_block_device() && info.rdev() == self.target.number
        };

        if !matches {
            return Err(io::Error::other("Disk service opened a different drive"));
        }

        if file.seek(SeekFrom::End(0))? < self.image_size {
            return Err(io::Error::other("Drive is too small for this image"));
        }

        Ok(file)
    }
}
