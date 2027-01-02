use std::{cell::RefCell, sync::mpsc::Sender};
use stilra_sys::event::Signals;

use super::devices::Devices;
pub use wm_boot::startup::deadline;
use wm_boot::startup::wait_for_output;
use wm_kms::{plan::Options, plan::Plan, plan::Result};

#[derive(Default)]
pub(crate) struct Startup {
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
