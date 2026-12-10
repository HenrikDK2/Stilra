// The blur grid: the Gaussian of a blur radius on an output-aligned grid.

pub struct Grid {
    pub scale: i32,
    sigma: f32,
    reach: i32,
}

impl Grid {
    pub fn new(radius: u16) -> Self {
        let mut scale = 1;

        while scale * 12 <= i32::from(radius) {
            scale *= 2;
        }

        let sigma = f32::from(radius) / (2 * scale) as f32;
        // Cell averaging and linear reconstruction contribute variance too.
        let sigma = (sigma * sigma - if scale > 1 { 0.25 } else { 0.0 })
            .max(0.0)
            .sqrt();

        Self {
            scale,
            sigma,
            reach: (3.5 * sigma).ceil() as i32,
        }
    }

    /// Full-screen filtering uses a coarse grid at higher radii to bound work.
    pub(crate) fn overview(amount: f32) -> Self {
        let scale = 4;
        let cells = 8.0 * amount / scale as f32;
        let sigma = (cells * cells - 0.25).max(0.025).sqrt();

        let reach = if sigma < 0.25 {
            0
        } else {
            (3.5 * sigma).ceil() as i32
        };

        Self {
            scale,
            sigma,
            reach,
        }
    }

    pub fn halo(&self) -> i32 {
        (self.reach + 2) * self.scale
    }

    /// Gaussian sigma in grid cells.
    pub fn sigma(&self) -> f32 {
        self.sigma
    }

    /// Kernel half-width in grid cells.
    pub fn reach(&self) -> i32 {
        self.reach
    }
}
