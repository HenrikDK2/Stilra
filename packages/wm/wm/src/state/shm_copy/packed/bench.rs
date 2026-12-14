//! Native copy timing. This fixture uses only the baseline `copy_into` API;
//! copy it and its module declaration into either revision for paired runs.
use super::copy_into;
use std::{hint::black_box, os::unix::fs::FileExt};
use stilra_sys::{
    memory::{Mapping, PixelMemory, anonymous_file, seal_size},
    scheduling::thread_cpu_ns,
    time::monotonic_ns,
};

struct Case {
    name: &'static str,
    width: usize,
    stride: usize,
    rows: usize,
    sealed: bool,
}

#[test]
#[ignore = "native CPU/wall timing; run explicitly without competing workloads"]
fn pitched_copy_cpu_and_wall() {
    for (name, width, stride, rows) in [
        ("small", 256, 512, 64),
        ("panel", 8680, 12800, 260),
        ("wide-pitch", 8672, 25600, 338),
        ("large", 17360, 32768, 2456),
    ] {
        measure(Case {
            name,
            width,
            stride,
            rows,
            sealed: false,
        });
    }
}

#[test]
#[ignore = "native CPU/wall timing; run explicitly without competing workloads"]
fn packed_and_sealed_copy_cpu_and_wall() {
    for sealed in [false, true] {
        measure(Case {
            name: "packed",
            width: 17360,
            stride: 17360,
            rows: 2456,
            sealed,
        });
    }
}

fn measure(case: Case) {
    let offset = 37;
    let length = offset + (case.rows - 1) * case.stride + case.width;
    let source: Vec<u8> = (0..length)
        .map(|pos| (pos.wrapping_mul(17) ^ (pos >> 8)) as u8)
        .collect();
    let expected: Vec<u8> = (0..case.rows)
        .flat_map(|row| {
            source[offset + row * case.stride..offset + row * case.stride + case.width]
                .iter()
                .copied()
        })
        .collect();
    let file = anonymous_file().unwrap();
    file.write_all_at(&source, 0).unwrap();
    drop(source);
    if case.sealed {
        seal_size(&file).unwrap();
    }
    let map = Mapping::new(&file, length).unwrap();
    let mut dst = PixelMemory::new(expected.len());
    assert!(
        copy_into(&map, &file, offset, case.stride, case.width, &mut dst),
        "native copy unavailable; do not time a failed or substituted path"
    );
    assert_eq!(&dst[..], expected);

    // The sweep removes source page-table entries, not the memfd's cached data.
    // Fresh destinations also incur their first-write faults. Allocation,
    // discard, and byte equality checks stay outside each timed interval.
    let iterations = ((256 * 1024 * 1024) / expected.len()).clamp(4, 512);
    for mode in ["warm", "source-swept", "source-swept-fresh-destination"] {
        let mut cpu = Vec::with_capacity(iterations);
        let mut wall = Vec::with_capacity(iterations);
        for _ in 0..iterations {
            if mode != "warm" {
                map.discard_resident_pages();
            }
            if mode == "source-swept-fresh-destination" {
                dst = PixelMemory::new(expected.len());
            }
            let started = monotonic_ns();
            let before = thread_cpu_ns();
            let copied = copy_into(
                black_box(&map),
                &file,
                offset,
                case.stride,
                case.width,
                black_box(&mut dst),
            );
            cpu.push(thread_cpu_ns() - before);
            wall.push(monotonic_ns() - started);
            assert!(copied);
            assert_eq!(&dst[..], expected);
        }
        let cpu_total: u64 = cpu.iter().sum();
        let wall_total: u64 = wall.iter().sum();
        cpu.sort_unstable();
        wall.sort_unstable();
        println!(
            "SHM_COPY,{},{mode},{},{},{},{},{},{},{},{},{}",
            case.name,
            case.sealed,
            case.width,
            case.stride,
            expected.len(),
            iterations,
            cpu_total,
            wall_total,
            cpu[iterations / 2],
            wall[iterations / 2]
        );
    }
}
