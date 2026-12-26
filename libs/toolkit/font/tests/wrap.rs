//! Isolated process for allocation measurements across all threads.
use stilra_font::{Face, Font, Layout};
use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn invisible_suffix_does_not_increase_wrap_allocations() {
    let font = Font::parse(include_bytes!("fixtures/NotoSans.ttf").as_slice()).unwrap();
    let layout = Layout::new(vec![Face::new(&font, 20., 400, false).unwrap()]).unwrap();
    let width = layout.measure("AV ") + 0.01;
    let short = "AV To ".repeat(128);
    let long = short.repeat(100);
    for max in [1, 3, 200] {
        let run = |text: &str| {
            let before = allocation_totals();
            count_allocations(true);
            let result = layout.wrap(text, width, max);
            count_allocations(false);
            let after = allocation_totals();
            (result, after.0 - before.0, after.1 - before.1)
        };
        let _warm = run(&short);
        let reference = run(&short);
        let extended = run(&long);
        eprintln!(
            "lines={max} allocations={} bytes={}",
            extended.1, extended.2
        );
        assert_eq!(reference, extended);
    }
}
