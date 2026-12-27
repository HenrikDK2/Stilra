use super::*;

#[test]
fn absent_cache_bounds_entry_count_and_oversized_names() {
    let mut themes = Themes::with_chain(Vec::new(), Vec::new());
    let oversized = "x".repeat(300);
    themes.note_absent(&oversized);
    assert!(themes.absent.is_empty());

    for i in 0..5000 {
        themes.note_absent(&format!("missing-icon-{i}"));
    }
    assert!(themes.absent.len() <= 4096);
}

#[test]
fn duplicate_batches_resume_after_failed_candidates() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let dir = stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".icon-duplicate-")
        .unwrap();
    std::fs::write(dir.path().join("a.png"), b"broken").unwrap();
    std::fs::write(
        dir.path().join("a.svg"),
        "<svg width='1' height='1'><rect width='1' height='1' fill='red'/></svg>",
    )
    .unwrap();
    for on in [false, true] {
        let mut themes = Themes::with_chain(Vec::new(), vec![dir.path().to_owned()]);
        let attempts = AtomicUsize::new(0);
        let images = stilra_sys::opt::with_opt("icon-parallel-decode", on, || {
            themes.batch(&[("a", 16); 12], &|p, side| {
                attempts.fetch_add(1, Ordering::Relaxed);
                load::load_stamped(p, side)
            })
        });
        assert_eq!(attempts.into_inner(), 2);
        for image in images {
            assert_eq!(image.unwrap().pixels, [0xffff0000; 256]);
        }
    }
}
