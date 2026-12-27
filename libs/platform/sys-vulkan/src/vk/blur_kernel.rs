//! Gaussian coefficients shared by repeated blur passes on one canvas.

/// Inputs that determine cached grid pixels, before reconstruction and frost.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct GridKernel {
    pub scale: i32,
    pub sigma_bits: u32,
    pub reach: i32,
    pub smooth: bool,
}

/// A fixed cache avoids repeating the Gaussian normalization for each pass
/// and damage rectangle. Animated overview kernels replace old entries.
#[derive(Default)]
pub(super) struct Kernels {
    entries: [Option<Entry>; 16],
    next: usize,
}

#[derive(Clone, Copy)]
struct Entry {
    sigma: u32,
    reach: i32,
    weights: (f32, f32),
}

impl Kernels {
    /// Only sigma and reach determine the coefficients; output size, grid
    /// scale, frost and pass do not enter the Gaussian normalization.
    pub(super) fn get(&mut self, sigma: f32, reach: i32) -> (f32, f32) {
        let bits = sigma.to_bits();
        if let Some(entry) = self
            .entries
            .iter()
            .flatten()
            .find(|entry| entry.sigma == bits && entry.reach == reach)
        {
            return entry.weights;
        }

        let weights = kernel(sigma, reach);
        self.entries[self.next] = Some(Entry {
            sigma: bits,
            reach,
            weights,
        });
        self.next = (self.next + 1) % self.entries.len();
        weights
    }
}

/// The shader's weight ratio of tap 1 to tap 0 and reciprocal weight sum.
/// Keep the original f64 calculation, including its summation order, so
/// hits and misses upload exactly the same f32 coefficients.
fn kernel(sigma: f32, reach: i32) -> (f32, f32) {
    let sigma = f64::from(sigma);
    let ratio = if reach == 0 || sigma <= 0.0 {
        0.0
    } else {
        (-0.5 / (sigma * sigma)).exp()
    };
    let total: f64 = (-reach..=reach).map(|k| ratio.powi(k * k)).sum();

    (ratio as f32, (1.0 / total) as f32)
}

#[cfg(test)]
mod tests;
