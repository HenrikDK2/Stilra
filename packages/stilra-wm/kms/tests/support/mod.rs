//! Fixtures shared by the hot-path microbenches and allocation tests.
#![allow(dead_code, reason = "each test and bench target uses part of it")]
use stilra_color::IccProfile;
use stilra_sys_vulkan_api::vk::ScanoutImage;
use wm_core_api::damage::Damage;
use wm_core_api::layout::Rect;
use wm_kms::gpu_target::GpuTargets;
use wm_kms::planes::{Cursor, Format, Layer, Plan, PlaneModel, Planner};
use wm_kms::scanout::FakeDevice;
use wm_kms::scanout::caps::KmsPlane;
use wm_kms::scanout::device::fake_planes;
use wm_kms::scanout::request::{Assignment, Shown, push_plane};
use wm_kms::sdr_lut::{self, Caps};
use wm_kms::timing::Timing;
use wm_settings::config::ColorTuning;

const BOUNDS: Rect = Rect {
    x: 0,
    y: 0,
    w: 2560,
    h: 1440,
};

pub struct Planning {
    planner: Box<Planner>,
    generation: u64,
}

impl Planning {
    pub fn new() -> Self {
        let model: PlaneModel = "overlays=4".parse().unwrap();
        let mut planning = Self {
            planner: Planner::new(model),
            generation: 0,
        };
        planning.frame();
        planning
    }

    /// One frame: twelve windows, bottom to top, and the pointer.
    pub fn frame(&mut self) -> Option<Plan> {
        let layers = self.planner.begin();

        for id in 0..12 {
            let rect = Rect::new(40 + id * 180, 40 + (id % 3) * 300, 400, 260);
            layers.push(Layer {
                yuv: None,
                id: id as u32,
                rect,
                source: (rect.w, rect.h),
                format: Format::linear(b"XR24"),
                opaque: true,
                plain: true,
                dmabuf: true,
            });
        }

        self.generation += 1;
        let cursor = Cursor {
            rect: Rect::new(100, 100, 24, 24),
            format: Format::linear(b"AR24"),
        };

        self.planner.finish(BOUNDS, cursor, self.generation)
    }

    /// The dma-buf feedback question asked per watched surface and frame.
    pub fn candidate(&self) -> Option<usize> {
        self.planner.candidate(11).map(|found| found.formats.len())
    }
}

pub struct Request {
    planes: Vec<KmsPlane>,
    out: Vec<Assignment>,
}

impl Request {
    pub fn new() -> Self {
        let model: PlaneModel = "overlays=4".parse().unwrap();

        Self {
            planes: fake_planes(&model),
            out: Vec::with_capacity(96),
        }
    }

    pub fn build(&mut self) -> usize {
        self.out.clear();
        let shown = Shown {
            fb: 7,
            source: BOUNDS,
            destination: BOUNDS,
            fence: Some(9),
        };

        for plane in &self.planes {
            push_plane(&mut self.out, plane, 51, Some(&shown));
        }

        self.out.len()
    }
}

pub struct Targets(GpuTargets);

impl Targets {
    pub fn new() -> Self {
        let image = || ScanoutImage {
            fd: stilra_sys::memory::anonymous_file().unwrap().into(),
            width: 2560,
            height: 1440,
            modifier: 0,
            planes: vec![(0, 2560 * 4)],
        };
        let mut device: FakeDevice = "default".parse().unwrap();

        Self(GpuTargets::new(&mut device, &[image(), image()], *b"XR24").unwrap())
    }

    pub fn frame(&mut self) -> usize {
        let targets = &mut self.0;
        let index = targets.acquire().unwrap();
        let mut dirty = Damage::new(2560, 1440);
        dirty.add(Rect::new(10, 10, 200, 100));
        let stale = targets.stale(index).count();
        targets.damage_others(index, dirty.iter());
        targets.rendered(index);
        targets.committed();
        targets.flipped();
        stale
    }
}

pub struct Pacing {
    timing: Timing,
    now: u64,
}

impl Pacing {
    pub fn new() -> Self {
        let mut pacing = Self {
            timing: Timing::new(144_000).blanking(1440, 1481),
            now: 1_000_000_000,
        };

        for _ in 0..128 {
            pacing.frame();
        }

        pacing
    }

    pub fn frame(&mut self) -> Option<u64> {
        let period = 6_944_444;
        self.now += period;
        self.timing.observe(self.now, false);
        let deadline = self.timing.deadline(self.now)?;
        self.timing.wake(deadline);
        self.timing.woke(deadline + 40_000);
        self.timing.compose_done(deadline + 600_000);
        self.timing
            .gpu_done_measured(deadline + 1_900_000, None, None);
        self.timing.flip_landed(self.now + period);
        Some(deadline)
    }
}

/// Display-P3-like colorants adapted to D50.
const WIDE_D50: [[f32; 3]; 3] = [
    [0.5151, 0.2412, -0.0011],
    [0.2920, 0.6922, 0.0419],
    [0.1571, 0.0666, 0.7841],
];

/// A matrix ICC profile with `rXYZ`, `gXYZ`, `bXYZ` and a D50 `wtpt`.
fn wide_profile() -> IccProfile {
    let mut bytes = vec![0; 128];
    bytes[16..20].copy_from_slice(b"RGB ");
    bytes[20..24].copy_from_slice(b"XYZ ");
    bytes[36..40].copy_from_slice(b"acsp");
    bytes.extend(4u32.to_be_bytes());

    for (index, name) in [b"rXYZ", b"gXYZ", b"bXYZ", b"wtpt"].iter().enumerate() {
        bytes.extend(*name);
        bytes.extend((128 + 4 + 48 + index as u32 * 20).to_be_bytes());
        bytes.extend(20u32.to_be_bytes());
    }

    for colorant in WIDE_D50.into_iter().chain([[0.9642, 1.0, 0.8249]]) {
        bytes.extend(b"XYZ \0\0\0\0");

        for value in colorant {
            bytes.extend(((value * 65536.).round() as i32).to_be_bytes());
        }
    }

    IccProfile::parse(&bytes).unwrap()
}

/// The color tables of one tuning step: per channel, or split for a wide-gamut profile.
pub struct ColorTables {
    tuning: ColorTuning,
    profile: Option<IccProfile>,
}

impl ColorTables {
    pub fn new(wide: bool) -> Self {
        Self {
            tuning: ColorTuning {
                brightness: 80,
                ..ColorTuning::default()
            },
            profile: wide.then(wide_profile),
        }
    }

    /// Computes, checks and serializes the blobs; `None` keeps the shader.
    pub fn step(&self) -> Option<usize> {
        let caps = Caps {
            gamma: 1024,
            degamma: Some(1024),
            ctm: true,
        };
        let tables = sdr_lut::tables(&self.tuning, None, &self.profile, caps)?;
        let degamma = tables.degamma_bytes().map_or(0, |bytes| bytes.len());
        let ctm = tables.ctm_bytes().map_or(0, |bytes| bytes.len());

        Some(tables.gamma_bytes().len() + degamma + ctm)
    }
}
