//! Memory dump writers against a process with a compositor-like mapping count.
//! Run with `cargo bench -p wm-profile-memory --bench memory -- --counters`.

use std::collections::BTreeMap;

use stilra_microbench::{Bench, CountingAlloc, black_box};
use wm_profile_memory::{BeforeCopy, ProcessMaps, Window, observe, write_process, write_snapshot};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const THREADS: usize = 1500;

fn main() {
    let mut bench = Bench::from_args();

    // Every parked thread adds a stack and a guard mapping; the named-page trick needs
    // CONFIG_ANON_VMA_NAME, which not every host has.
    let gate = std::sync::Arc::new(std::sync::Barrier::new(THREADS + 1));
    let parked = (0..THREADS)
        .map(|_| {
            let gate = std::sync::Arc::clone(&gate);
            std::thread::Builder::new()
                .stack_size(128 << 10)
                .spawn(move || {
                    gate.wait();
                })
                .expect("spawn bench thread")
        })
        .collect::<Vec<_>>();

    stilra_trace::profile::start();
    for window in 0..64 {
        for surface in 1..32 {
            stilra_trace::profile::memory("memory:Surface buffers", 4096, surface, (32, 32));
            stilra_trace::profile::memory("memory:Surface textures", 4096, surface, (32, 32));
        }

        black_box(window);
        stilra_trace::profile::finish_memory_sample();
    }

    let recording = stilra_trace::profile::stop();
    let types = (1..32_u32)
        .map(|id| (u64::from(id), format!("app{}", id % 4)))
        .collect::<BTreeMap<_, _>>();

    let maps = ProcessMaps::read();
    let before = BeforeCopy::read();
    let mut out = Vec::with_capacity(8 << 20);

    bench.run("memory/observe", || observe(|| ()));
    bench.run("memory/kernel_json", || {
        out.clear();
        write_process(&mut out, black_box(&maps)).map(|_| out.len())
    });
    // No trace samples: the kernel section and the fixed members around it.
    let empty = stilra_trace::profile::Snapshot::default();
    bench.run("memory/empty_capture_json", || {
        out.clear();
        write_snapshot(&mut out, &empty, black_box(&maps), None, &before, &types)
            .map(|()| out.len())
    });
    bench.run("memory/snapshot_json", || {
        out.clear();
        write_snapshot(&mut out, &recording, &maps, None, &before, &types).map(|()| out.len())
    });
    bench.run("memory/before_copy_json", || {
        out.clear();
        before.write(&mut out).map(|()| out.len())
    });
    bench.run("memory/window_json", || {
        out.clear();
        Window::since(0).write(&mut out).map(|()| out.len())
    });
    gate.wait();
    for thread in parked {
        thread.join().expect("parked bench thread");
    }
}
