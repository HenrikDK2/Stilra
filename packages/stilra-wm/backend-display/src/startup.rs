//! The devices and the first monitor, before the compositor is built.

use std::{cell::RefCell, sync::mpsc::Sender};
use stilra_sys::event::Signals;

use wm_backend_kms::devices::Devices;
pub use wm_boot::startup::deadline;
use wm_boot::startup::wait_for_output;
use wm_kms_plan::plan::{Options, Plan, Result};

#[derive(Default)]
pub struct Startup {
    pub devices: Option<RefCell<Devices>>,
    pub plan: Option<Plan>,
    pub deadline: Option<Sender<()>>,
}

impl Startup {
    pub fn prepare(
        backend: &str,
        options: &Options,
        signals: &Signals,
        scale: u32,
    ) -> Result<Option<Self>> {
        if backend != "kms" {
            return Ok(Some(Self::default()));
        }

        let mut devices = Devices::new()?;
        let Some(plan) = wait_for_output(signals, || devices.discover(options))? else {
            return Ok(None);
        };

        Ok(Some(Self {
            devices: Some(RefCell::new(devices)),
            plan: Some(plan),
            deadline: Some(deadline(scale)?),
        }))
    }
}
