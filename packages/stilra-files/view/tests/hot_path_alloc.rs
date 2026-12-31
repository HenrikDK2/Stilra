//! Zero-allocation hot-path verification for list scrolling, hit-testing,
//! label resolution, and thumbnail slot/replan operations.

use files_core::{Entries, Kind, Sort};
use files_dialogs::layout::Layout;
use files_view::{
    grid::{Slots, Thumbnails},
    list::List,
};
use stilra_app::Size;
use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn count_allocs(work: impl FnOnce()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();
    after - before
}

#[test]
fn list_scroll_hit_label_and_thumbnail_slots_allocate_zero() {
    let mut entries = Entries::default();
    for i in 0..256 {
        entries
            .push(format!("document-{i:04}.txt").as_ref(), Kind::File)
            .unwrap();
    }

    entries.view(Sort::default(), false, "");
    let layout = Layout::initial(Size::new(1240, 780), 200, Default::default(), None, None);
    let mut list = List::default();
    list.entries = entries;
    list.sync_scroller(layout);

    let first_id = list.entries.visible()[0];
    let first_name = list.entries.name(first_id).unwrap().to_os_string();

    let mut slots = Slots::default();
    // Prime 4 decoder lane slots once.
    for lane in 0..4 {
        let _ = slots.issue(lane);
    }

    let mut thumbs = Thumbnails::default();

    let allocs = count_allocs(|| {
        for tick in 1..=64u64 {
            list.scroll = (tick as i32) * 8;
            list.sync_scroller(layout);
            let _ = list.tick_scroller(tick * 16_000_000, 1);
            let _ = list.scroll_deadline(tick * 16_000_000, true);
            let _ = list.hit(layout, 260, 120);
            let label = list.label_for(first_id, &first_name);
            assert_eq!(label.as_ref(), "document-0000.txt");

            slots.begin();
            for lane in 0..4 {
                assert!(slots.want(lane));
                assert!(slots.current(lane));
            }

            slots.cancel_unwanted();
            thumbs.replan();
            assert!(!thumbs.has_previews());
        }
    });

    assert_eq!(
        allocs, 0,
        "list scroll/hit/label and thumbnail slot hot paths must allocate zero bytes, got {allocs} allocs"
    );
}
