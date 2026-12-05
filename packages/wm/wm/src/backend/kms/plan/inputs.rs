use super::Result;
use std::path::PathBuf;
use stilra_sys::{
    device,
    evdev::{Device, Kind},
};

/// An input device wm reads in the KMS session.
pub(in crate::backend::kms) struct ReadableInput {
    pub path: PathBuf,
    pub name: String,
    pub device: Device,
    pub kind: Kind,
    pub keyboard: bool,
}

pub(in crate::backend::kms) fn open_new_inputs(
    verbose: bool,
    mut open: impl FnMut(&std::path::Path) -> std::io::Result<Device>,
    known: impl Fn(&std::path::Path) -> bool,
) -> Result<Vec<ReadableInput>> {
    let mut devices = Vec::new();

    for input in device::inputs()?
        .into_iter()
        .filter(|i| i.keyboard || i.relative_pointer || i.absolute)
    {
        if known(&input.node) {
            continue;
        }

        let opened = open(&input.node).and_then(|d| Ok((d.capabilities()?, d.identity()?, d)));

        match opened {
            Ok((caps, id, d)) if caps.kind().is_some() => {
                // The Steam Controller Puck emulates a USB keyboard even with no controller paired.
                let keyboard =
                    caps.keyboard() && (id.bustype, id.vendor, id.product) != (3, 0x28de, 0x1304);
                let kind = caps.kind().unwrap_or(Kind::Keyboard);
                stilra_log::info!(
                    "input",
                    device = input.node,
                    name = input.name,
                    kind = kind,
                    keyboard = keyboard,
                    "opened input device"
                );

                if verbose {
                    println!(
                        "input {} {} readable kind={kind:?} keyboard={keyboard}",
                        input.node.display(),
                        input.name,
                    );
                }

                devices.push(ReadableInput {
                    path: input.node,
                    name: input.name,
                    device: d,
                    kind,
                    keyboard,
                });
            }
            Ok(_) => stilra_log::warn!(
                "input",
                "skipping {}: no keyboard, pointer, touch or tablet capability",
                input.node.display()
            ),
            Err(e) => stilra_log::warn!(
                "input",
                device = input.node,
                name = input.name,
                "open failed: {e}"
            ),
        }
    }

    Ok(devices)
}

pub(in crate::backend::kms) fn readable_inputs(verbose: bool) -> Result<()> {
    let devices = open_new_inputs(verbose, |path| Device::open(path), |_| false)?;

    if !devices.iter().any(|d| d.keyboard) {
        return Err("no readable keyboard; join the input group and log in again, or install a udev uaccess rule".into());
    }

    Ok(())
}
