use super::Result;
use std::path::PathBuf;
use stilra_sys::device;

pub(in crate::backend::kms) fn readable_inputs(
    verbose: bool,
) -> Result<Vec<(PathBuf, stilra_sys::evdev::Device, bool)>> {
    let mut devices = Vec::new();

    for input in device::inputs()?
        .into_iter()
        .filter(|i| i.keyboard || i.relative_pointer)
    {
        let opened = stilra_sys::evdev::Device::open(&input.node)
            .and_then(|d| Ok((d.capabilities()?, d.identity()?, d)));
        match opened {
            Ok((caps, id, d)) if caps.keyboard() || caps.relative[0] & 3 == 3 => {
                // The Steam Controller Puck emulates a USB keyboard even with no controller paired.
                let keyboard =
                    caps.keyboard() && (id.bustype, id.vendor, id.product) != (3, 0x28de, 0x1304);
                if verbose {
                    println!(
                        "input {} {} readable keyboard={}",
                        input.node.display(),
                        input.name,
                        keyboard
                    );
                }

                devices.push((input.node, d, keyboard));
            }
            Ok(_) => eprintln!(
                "skipping {}: no keyboard or relative pointer capability",
                input.node.display()
            ),
            Err(e) => eprintln!("skipping {} ({}): {e}", input.node.display(), input.name),
        }
    }

    if !devices.iter().any(|d| d.2) {
        return Err("no readable keyboard; join the input group and log in again, or install a udev uaccess rule".into());
    }

    Ok(devices)
}
