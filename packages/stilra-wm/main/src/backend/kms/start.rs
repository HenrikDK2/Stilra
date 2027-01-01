//! State glue of the KMS options (`wm_kms::Options`): starts the planner, scanout and
//! output color on `State` from a discovered plan, and runs `--dry-run`.
use super::Options;
use super::Pixels;
use super::Plan;
use super::plan::Result;
use super::scanout::Scanout;
use crate::output::output_scale::set_named_hdr;
use crate::render::output_color::Settings;
use crate::render::output_color::{self};
use crate::render::planes::PlaneModel;
use crate::render::planes::Planner;
use crate::state::State;

use stilra_sys_display::drm::Card;
use wm_kms::scanout::setup::device_planes;

/// Plane discovery can fail without replacing the active planner or its imports.
pub(super) struct PreparedPlanes {
    scanout: Option<Box<Scanout>>,
    planner: Option<Box<Planner>>,
    /// The KMS node's device number.
    device: Option<u64>,
}

impl PreparedPlanes {
    pub(super) fn new(options: &Options, gpu: bool, plan: &Plan) -> Result<Self> {
        Self::beside(options, gpu, plan, &[])
    }

    /// Without the overlay planes `taken` by other monitors.
    pub(super) fn beside(options: &Options, gpu: bool, plan: &Plan, taken: &[u32]) -> Result<Self> {
        if !options.scanout && !gpu {
            return Ok(Self {
                scanout: None,
                planner: None,
                device: None,
            });
        }
        let device = device_planes(
            (&plan.card, taken),
            plan.pipe,
            plan.plane,
            plan.cursor,
            &plan.mode,
        )?;
        Ok(Self {
            scanout: Some(Scanout::new(device.planes, plan.crtc, &device.model)),
            planner: options.scanout.then(|| Planner::new(device.model)),
            device: node_number(&plan.card),
        })
    }

    pub(super) fn install(self, state: &mut State) {
        state.direct.scanout = self.scanout;
        state.direct.planes = self.planner;
        state.direct.device = self.device;
    }
}

/// The device number of `card`'s node, the target of SCANOUT feedback tranches.
fn node_number(card: &Card) -> Option<u64> {
    use std::os::fd::AsFd;
    use std::os::unix::fs::MetadataExt;

    let owned = card.as_fd().try_clone_to_owned().ok()?;
    std::fs::File::from(owned)
        .metadata()
        .ok()
        .map(|meta| meta.rdev())
}

/// Starts of the root's subsystems from the KMS options; implemented on [`Options`].
pub(crate) trait Start {
    /// Starts the planner from `--planes` `model` (with `--kms-fake`: also a fake
    /// scanout) or, with `--scanout auto`, from the planes of the KMS output `plan`.
    fn start_planes(
        &mut self,
        state: &mut State,
        model: Option<PlaneModel>,
        plan: Option<&Plan>,
    ) -> Result<()>;

    fn start_color(&self, state: &mut State, plan: Option<&Plan>, backend: &str);

    /// Headless color start: the fixture display and its monitor state.
    fn start_named_color(&self, state: &mut State);

    /// The fake-clock session of `--kms-fake clock`, or `None` without it.
    fn fake_clock(&self, refresh: u32) -> Option<super::fake_clock::Clock>;
}

impl Start for Options {
    fn fake_clock(&self, refresh: u32) -> Option<super::fake_clock::Clock> {
        super::fake_clock::clock(self, refresh)
    }

    fn start_planes(
        &mut self,
        state: &mut State,
        model: Option<PlaneModel>,
        plan: Option<&Plan>,
    ) -> Result<()> {
        if let Some(mut model) = model {
            if let Some(device) = self.fake.take() {
                super::scanout::kms_like(&mut model);
                state.direct.scanout = Some(Scanout::fake(device, &model));
            }

            state.direct.planes = Some(Planner::new(model));
            return Ok(());
        }

        let Some(plan) = plan.filter(|_| self.scanout || state.render.gpu.is_some()) else {
            return Ok(());
        };

        let prepared = PreparedPlanes::new(self, state.render.gpu.is_some(), plan)?;
        state.direct.scanout = prepared.scanout;

        if self.scanout {
            state.direct.planes = prepared.planner;
            state.direct.device = prepared.device;
        }

        Ok(())
    }

    fn start_color(&self, state: &mut State, plan: Option<&Plan>, backend: &str) {
        let white = self.tuning.reference_white;
        let tuning = self.tuning.clone();

        if backend == "headless" {
            self.start_named_color(state);
            return;
        }

        if let Some(h) = plan.and_then(|p| p.color.hdr.as_ref()) {
            let settings = Settings {
                white,
                frame_average: h.frame_average,
                edid_primaries: h.primaries,
                peak: h.peak,
                min: h.min,
                tuning,
                monitor: Default::default(),
            }
            .with_monitor(
                output_color::Monitor::load(
                    Some(&h.identity),
                    plan.map_or("", |p| p.name.as_str()),
                )
                .with_range(h.range),
            );

            output_color::start_with_target(state, settings, Pixels::Pending);
        } else {
            let settings = Settings {
                white,
                frame_average: None,
                edid_primaries: None,
                peak: None,
                min: None,
                tuning,
                monitor: Default::default(),
            };

            output_color::start_sdr(state, settings);
        }
    }

    fn start_named_color(&self, state: &mut State) {
        let fixture = output_color::fixture_edid();
        let settings = Settings {
            white: self.tuning.reference_white,
            frame_average: fixture.1,
            edid_primaries: fixture.0,
            peak: self.overrides.peak_nits,
            min: self.overrides.min_nits,
            tuning: self.tuning.clone(),
            monitor: Default::default(),
        }
        .with_monitor(output_color::Monitor::fixture(
            state
                .outputs
                .first()
                .map_or("", |output| output.name.as_str()),
        ));

        state.hdr.per_output = Some(self.hdr);
        set_named_hdr(state, &self.named, self.hdr_global, &settings);

        if state.render.output_color.is_none() {
            output_color::start_sdr(state, settings);
        }
    }
}

/// `--dry-run`: prints the plan of the matching connector and the renderer it would
/// open, or with `--kms-snapshot` the plan of a saved device.
pub fn dry_run(opts: &Options, renderer: crate::gpu::Selection) -> Result<()> {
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
