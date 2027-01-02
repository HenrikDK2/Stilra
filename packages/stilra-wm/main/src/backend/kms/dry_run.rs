//! What `--dry-run` prints.

use stilra_sys_display::drm::Card;
use wm_kms::{plan::Options, plan::Plan, plan::Result};

/// `--dry-run`: prints the plan of the matching connector and the renderer it would
/// open, or with `--kms-snapshot` the plan of a saved device.
pub fn dry_run(opts: &Options, renderer: wm_gpu::options::Selection) -> Result<()> {
    let Some(dir) = &opts.snapshot else {
        // A live dry run is the preflight of `tty-check`: refuse off the foreground text VT.
        stilra_sys_display::device::vt::Console::check()?;
        let plan = Plan::discover(opts, |path| Card::open(path, false))?
            .ok_or("no matching connected output")?;
        let size = (plan.mode.hdisplay.into(), plan.mode.vdisplay.into());
        let gpu = renderer.open::<stilra_sys_vulkan::vk::Canvas>("kms", size)?;
        println!(
            "renderer={}",
            if gpu.lavapipe() { "lavapipe" } else { "vulkan" }
        );
        return wm_kms::plan::readable_inputs(true);
    };

    Plan::print_snapshot(dir, opts)
}
