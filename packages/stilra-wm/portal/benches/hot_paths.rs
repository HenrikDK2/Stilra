//! Microbenchmarks for the portal's frame bookkeeping, state files and
//! shortcut replies.
//! Run with `cargo bench -p stilra-portal --bench hot_paths -- --counters`.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use wm_portal::bench_api::{FrameCycle, GrantsFile, ShortcutReply, ShortcutStore, random_hex};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();

    let mut cycle = FrameCycle::default();
    bench.run("capture/frame_cycle_4_rects", || {
        black_box(cycle.frame(black_box(4)))
    });
    let mut overflow = FrameCycle::default();
    bench.run("capture/frame_cycle_40_rects", || {
        black_box(overflow.frame(black_box(40)))
    });

    let grants = GrantsFile::new(64);
    bench.run("permissions/grants_encode_64", || {
        black_box(grants.encode())
    });
    bench.run("permissions/grants_decode_64", || {
        black_box(grants.decode())
    });
    bench.run("permissions/random_hex_16", || black_box(random_hex(16)));

    let mut store = ShortcutStore::new(256);
    bench.run("shortcuts/store_encode_256", || black_box(store.encode()));
    bench.run("shortcuts/store_decode_256", || black_box(store.decode()));
    bench.run("shortcuts/store_unchanged_256", || store.unchanged());

    let reply = ShortcutReply::new(32);
    bench.run("shortcuts/list_reply_32", || black_box(reply.reply()));
}
