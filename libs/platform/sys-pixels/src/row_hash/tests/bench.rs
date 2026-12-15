//! Real-time kernel measurements compiled only by the row-hash test harness.

use super::*;
use std::{hint::black_box, time::Instant};

/// Compare against the previous VAES kernel, alternating the execution
/// order. Run with `cargo test --release -p stilra-sys-pixels row_speed --
/// --ignored --nocapture`. These are kernel timings, not compositor CPU savings.
#[test]
#[ignore = "timing, run by hand"]
fn row_speed() {
    if !is_x86_feature_detected!("aes")
        || !is_x86_feature_detected!("vaes")
        || !is_x86_feature_detected!("avx2")
    {
        eprintln!("VAES/AVX2 unavailable, cannot compare row kernels");
        return;
    }

    for (width, height, padding) in [
        (64, 1, 0),
        (68, 64, 7),
        (256, 64, 0),
        (319, 17, 7),
        (1024, 64, 0),
        (17520, 1, 0),
        (17520, 3, 0),
        (1024, 16384, 0),
        (4096, 4096, 0),
        (8192, 2048, 0),
        (17520, 2504, 0),
        (17936, 2608, 0),
        (9176, 938, 0),
        (8768, 2504, 0),
        (8760, 834, 0),
        (23552, 1856, 0),
        (11776, 928, 7),
    ] {
        compare(width, height, padding);
    }
}

fn compare(width: usize, height: usize, padding: usize) {
    let stride = width + padding;
    let bytes: Vec<_> = (0..1 + (height - 1) * stride + width)
        .map(|i| (i * 7 % 251) as u8)
        .collect();
    let image = &bytes[1..];
    let repeats = (1_048_576 / image.len()).clamp(1, 1024);
    let mut hashes = Vec::with_capacity(height);
    let mut times = [Vec::new(), Vec::new()];

    let mut expected = Vec::with_capacity(height);
    // SAFETY: the test checked AES, VAES and AVX2 before comparing.
    unsafe { previous(image, stride, width, &mut expected) };
    assert!(append(image, stride, width, &mut hashes));
    assert_eq!(hashes, expected);

    for pair in 0..80 {
        for arm in [pair % 2, 1 - pair % 2] {
            let start = Instant::now();
            for _ in 0..repeats {
                hashes.clear();
                // SAFETY: the test checked AES, VAES and AVX2 before comparing.
                unsafe {
                    if arm == 0 {
                        previous(black_box(image), stride, width, &mut hashes);
                    } else {
                        append_wide(black_box(image), stride, width, &mut hashes);
                    }
                }
                black_box(&hashes);
            }
            // First pairs warm both paths and their input pages.
            if pair >= 16 {
                times[arm].push(start.elapsed().as_nanos() / repeats as u128);
            }
            assert_eq!(hashes.len(), height);
        }
    }

    for (arm, samples) in times.iter_mut().enumerate() {
        samples.sort_unstable();
        eprintln!(
            "{width} B x {height}, padding {padding}, arm {arm}: median {} ns, p95 {} ns",
            samples[31], samples[60]
        );
    }
}

#[target_feature(enable = "aes,vaes,avx2")]
fn previous(image: &[u8], stride: usize, width: usize, hashes: &mut Vec<u64>) {
    let first_seed = _mm256_set_epi64x(width as i64, 2, width as i64, 1);
    let second_seed = _mm256_set_epi64x(width as i64, 4, width as i64, 3);
    for row in image.chunks(stride) {
        let (blocks, tail) = row[..width].as_chunks::<64>();
        let (mut first, mut second) = (first_seed, second_seed);
        for block in blocks {
            let (left, right) = block.split_at(32);
            // SAFETY: both halves contain exactly 32 readable bytes.
            unsafe {
                first = _mm256_aesenc_epi128(first, _mm256_loadu_si256(left.as_ptr().cast()));
                second = _mm256_aesenc_epi128(second, _mm256_loadu_si256(right.as_ptr().cast()));
            }
        }
        hashes.push(finish_wide(width, first, second, tail));
    }
}
