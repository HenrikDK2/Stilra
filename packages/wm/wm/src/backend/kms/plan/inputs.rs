use super::Result;
use std::path::PathBuf;
use stilra_sys_display::{
    device,
    evdev::{Capabilities, Device, Kind},
};

/// An input device wm reads in the KMS session.
pub(in crate::backend::kms) struct ReadableInput {
    pub path: PathBuf,
    pub name: String,
    pub device: Device,
    pub kind: Kind,
    pub capabilities: Capabilities,
}

pub(in crate::backend::kms) fn open_new_inputs(
    verbose: bool,
    mut open: impl FnMut(&std::path::Path) -> std::io::Result<Device>,
    known: impl Fn(&std::path::Path) -> bool,
) -> Result<Vec<ReadableInput>> {
    let mut devices = Vec::new();

    for input in device::inputs()?
        .into_iter()
        .filter(|i| i.keys_or_pad || i.relative_pointer || i.absolute)
    {
        if known(&input.node) {
            continue;
        }

        let opened = open(&input.node).and_then(|d| Ok((d.capabilities()?, d.identity()?, d)));

        match opened {
            Ok((caps, id, d)) => {
                let Some(mut kind) = caps.kind() else {
                    continue;
                };

                let steam_puck = (id.bustype, id.vendor, id.product) == (3, 0x28de, 0x1304);

                // The Steam Controller Puck emulates a keyboard even when unpaired.
                if kind == Kind::Keyboard && steam_puck {
                    if !caps.mouse_events() {
                        continue;
                    }

                    kind = Kind::Mouse;
                }

                let typing_keyboard = kind == Kind::Keyboard && caps.keyboard();

                if verbose {
                    println!(
                        "input {} {} readable kind={kind:?} typing_keyboard={typing_keyboard}",
                        input.node.display(),
                        input.name,
                    );
                }

                devices.push(ReadableInput {
                    path: input.node,
                    name: input.name,
                    device: d,
                    kind,
                    capabilities: caps,
                });
            }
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

    let typing_keyboard = |d: &ReadableInput| d.kind == Kind::Keyboard && d.capabilities.keyboard();

    if !devices.iter().any(typing_keyboard) {
        return Err("no readable keyboard; join the input group and log in again, or install a udev uaccess rule".into());
    }

    Ok(())
}
