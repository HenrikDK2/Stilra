use super::*;

fn bits(weights: (f32, f32)) -> (u32, u32) {
    (weights.0.to_bits(), weights.1.to_bits())
}

#[test]
fn cached_coefficients_keep_exact_math_across_sigma_and_reach_changes() {
    let mut kernels = Kernels::default();
    for sigma in [0.0, -0.0, -1.0, 0.025, 0.5, 1.5, 3.464_101_6, 8.0, 16.0] {
        for reach in [0, 1, 2, 7, 13, 28, 56] {
            let expected = bits(kernel(sigma, reach));
            assert_eq!(bits(kernels.get(sigma, reach)), expected);
            assert_eq!(bits(kernels.get(sigma, reach)), expected);
        }
    }
}

#[test]
fn alternating_kernels_and_evicted_entries_never_reuse_other_coefficients() {
    let mut kernels = Kernels::default();
    for round in 0..3 {
        for index in 0..64 {
            let sigma = 0.5 + index as f32 / 8.0;
            let reach = 1 + (index + round) % 29;
            for (sigma, reach) in [(sigma, reach), (1.5, 3), (3.5, 13)] {
                assert_eq!(bits(kernels.get(sigma, reach)), bits(kernel(sigma, reach)));
            }
        }
    }
}

#[test]
fn zero_reach_and_sigma_keep_the_identity_kernel() {
    let mut kernels = Kernels::default();
    for (sigma, reach) in [(0.0, 0), (0.0, 13), (-1.0, 13), (3.5, 0)] {
        assert_eq!(kernels.get(sigma, reach), (0.0, 1.0));
    }
    let (ratio, norm) = kernels.get(1.0, 1);
    assert_eq!(ratio, (-0.5_f64).exp() as f32);
    assert_eq!(norm, (1.0 / (1.0 + 2.0 * (-0.5_f64).exp())) as f32);
}

#[test]
#[ignore = "measures repeated Gaussian setup without a Vulkan device"]
fn repeated_blur_kernel_setup() {
    use std::{hint::black_box, time::Instant};

    let specs = [(3.464_101_6, 13), (2.0, 7), (1.5, 6), (0.5, 2)];
    let mut kernels = Kernels::default();
    let start = Instant::now();
    for _ in 0..100_000 {
        for (sigma, reach) in specs {
            black_box(kernel(black_box(sigma), black_box(reach)));
        }
    }
    let uncached = start.elapsed();
    let start = Instant::now();
    for _ in 0..100_000 {
        for (sigma, reach) in specs {
            black_box(kernels.get(black_box(sigma), black_box(reach)));
        }
    }
    let cached = start.elapsed();
    eprintln!("400000 kernel setups: uncached {uncached:?}, cached {cached:?}");
}
