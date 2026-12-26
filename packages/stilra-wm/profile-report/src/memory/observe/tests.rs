use super::observe;
use crate::memory::{BeforeCopy, process::Window};

fn heap(before: &BeforeCopy) -> String {
    let mut out = Vec::new();
    before.write(&mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    let start = text.find(r#""heap":"#).unwrap();
    let end = text.find(r#","allocator""#).unwrap();
    text[start..end].to_owned()
}

#[test]
fn gauges_run_once_and_every_read_finishes() {
    let mut runs = 0;
    let (value, _before, maps) = observe(|| {
        runs += 1;
        7
    });
    assert_eq!((value, runs), (7, 1));
    assert!(maps.is_read(), "smaps was read");
}

#[test]
fn queued_reads_finish_before_later_writer_jobs_in_both_arms() {
    for on in [false, true] {
        let writer = crate::offload::Writer::start().unwrap();
        let (value, kernel) = stilra_sys::opt::with_opt("dump-kernel-on-worker", on, || {
            super::observe_queued(&writer, || 3)
        });
        assert_eq!(value, 3);
        let later = std::sync::Arc::clone(&kernel);
        writer.job(move || {
            let (_, maps) = later.get().expect("kernel reads ran first");
            assert!(maps.is_read());
            Ok(())
        });
        writer.finish().unwrap();
    }
}

#[test]
fn rollup_from_smaps_sums_every_mapping_and_keeps_missing_fields_unknown() {
    let smaps = concat!(
        "55d0-55e0 r-xp 00000000 08:01 42 /usr/bin/wm\n",
        "Rss:                  12 kB\nPss:                   6 kB\nPss_Anon:              0 kB\n",
        "Swap:                  0 kB\nVmFlags: rd ex\n",
        "7f00-7f10 rw-p 00000000 00:00 0 \n",
        "Rss:                  30 kB\nPss:                  30 kB\nPss_Anon:             30 kB\n",
        "Swap:                  4 kB\nVmFlags: rd wr\n",
    );
    let mut before = BeforeCopy::read_without_rollup();
    before.rollup_from_smaps(smaps, Window::since(0));
    assert_eq!(
        heap(&before),
        concat!(
            r#""heap":{"rss_kib":42,"pss_kib":36,"pss_anon_kib":30,"pss_file_kib":null,"#,
            r#""pss_shmem_kib":null,"swap_kib":4,"swap_pss_kib":null}"#
        )
    );
}

#[test]
fn rollup_from_live_smaps_matches_the_kernel_rollup() {
    let maps = crate::memory::ProcessMaps::read();
    let (text, window) = maps.text();
    let mut summed = BeforeCopy::read_without_rollup();
    summed.rollup_from_smaps(text, window);
    let read = BeforeCopy::read();
    let rss = |before: &BeforeCopy| {
        let heap = heap(before);
        let value = heap.split(r#""rss_kib":"#).nth(1).unwrap();
        value.split(',').next().unwrap().parse::<i64>().unwrap()
    };
    // Test threads allocate between the reads; allow a few MiB of drift.
    assert!((rss(&summed) - rss(&read)).abs() < 8 << 10);
}

#[test]
fn incomplete_or_overflowed_rollup_is_unknown() {
    let mut before = BeforeCopy::read_without_rollup();
    before.rollup_from_smaps(
        "10-20 r--p\nRss: 0 kB\nPss: 18446744073709551615 kB\n20-30 rw-p\nPss: 1 kB\n",
        Window::since(0),
    );
    assert!(heap(&before).contains(r#""rss_kib":null,"pss_kib":null"#));
}
