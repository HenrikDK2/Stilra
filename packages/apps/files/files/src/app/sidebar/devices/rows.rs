use std::{collections::BTreeMap, path::PathBuf};

use files_ops::devices::{Drive, visible_point};
use stilra_udisks::Disk;

pub(super) fn merge(
    mounted: &[Drive],
    disks: Option<&BTreeMap<String, Disk>>,
    show_unmounted: bool,
    hidden: &[String],
) -> Vec<Drive> {
    let mut groups = BTreeMap::<&str, Drive>::new();
    let mut local = Vec::new();
    let disks = disks.into_iter().flatten();
    let by_device: BTreeMap<_, _> = disks
        .clone()
        .flat_map(|(path, disk)| {
            disk.volumes
                .iter()
                .map(move |volume| (volume.device, path.as_str()))
        })
        .collect();

    for drive in mounted {
        if let Some(path) = drive
            .devices
            .iter()
            .find_map(|device| by_device.get(device))
        {
            groups
                .entry(path)
                .and_modify(|group| combine(group, drive))
                .or_insert_with(|| drive.clone());
        } else {
            local.push(drive.clone());
        }
    }

    for (path, disk) in disks {
        let mut drive = groups.remove(path.as_str()).unwrap_or_else(|| empty(disk));
        drive.service = Some(path.clone());
        drive.size = disk.size;
        drive.removable |= disk.removable;
        drive.can_eject = disk.can_power_off && disk.removable;
        drive.can_unmount = disk.volumes.iter().any(|volume| !volume.mounts.is_empty());

        if !disk.model.is_empty() {
            drive.name.clone_from(&disk.model);
        }

        for volume in &disk.volumes {
            let point = drive
                .points
                .iter()
                .filter(|point| volume.mounts.contains(point))
                .min()
                .cloned()
                .or_else(|| {
                    (!drive.devices.contains(&volume.device))
                        .then(|| {
                            volume
                                .mounts
                                .iter()
                                .filter(|point| visible_point(point, hidden))
                                .min_by_key(|point| point.as_os_str().len())
                                .cloned()
                        })
                        .flatten()
                });

            if let Some(point) = point {
                if !volume.label.is_empty() {
                    drive
                        .labels
                        .entry(point.clone())
                        .or_insert_with(|| volume.label.clone());
                }

                if !drive.points.contains(&point) {
                    drive.points.push(point);
                }
            }
        }

        let unmounted = !drive.can_unmount && show_unmounted;

        if !drive.points.is_empty() || unmounted {
            local.push(drive);
        }
    }

    local
}

fn empty(disk: &Disk) -> Drive {
    Drive {
        name: disk
            .volumes
            .iter()
            .max_by_key(|volume| volume.size)
            .map(|volume| volume.label.as_str())
            .filter(|label| !label.is_empty())
            .unwrap_or("Drive")
            .into(),
        points: Vec::<PathBuf>::new(),
        devices: Default::default(),
        labels: BTreeMap::new(),
        removable: false,
        service: None,
        size: 0,
        can_unmount: false,
        can_eject: false,
    }
}

fn combine(group: &mut Drive, drive: &Drive) {
    group.points.extend(drive.points.iter().cloned());
    group.devices.extend(&drive.devices);
    group.labels.extend(drive.labels.clone());
    group.removable |= drive.removable;
}
