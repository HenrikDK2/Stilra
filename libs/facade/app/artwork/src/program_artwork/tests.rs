use super::*;

#[test]
fn failed_cache_writes_and_trims_report_and_retry() {
    use stilra_os_files::file_tree::Stage;
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".art-cache-").unwrap();
    let file = dir.path().join("art.png");
    fs::write(
        &file,
        stilra_image_encode::Png::encode(&stilra_image_api::Image {
            width: 1,
            height: 1,
            pixels: vec![0xffff0000],
        })
        .unwrap(),
    )
    .unwrap();
    let root = dir.path().join("cache");
    let mut cache = DiskCache::open(root.clone()).unwrap();
    let index = root.join("index");
    let mut lookup = |disk, expected: Option<&str>| {
        let mut reported = None;
        let (tile, hit) = read_reporting(
            &file,
            (1, 1),
            Limits {
                disk,
                ..Limits::default()
            },
            Some(&mut cache),
            || false,
            |operation, error| {
                assert_eq!(error.kind(), std::io::ErrorKind::IsADirectory);
                reported = Some(operation);
            },
        )
        .unwrap();
        assert_eq!(reported, expected);
        assert_eq!(tile.pixels[0], 0xffff0000);
        if expected == Some("insert") {
            assert_eq!(
                cache.flush().unwrap_err().kind(),
                std::io::ErrorKind::IsADirectory
            );
        } else if expected.is_none() {
            cache.flush().unwrap();
        }
        hit
    };

    fs::create_dir(&index).unwrap();
    assert!(!lookup(4096, Some("insert")));
    fs::remove_dir(&index).unwrap();
    assert!(!lookup(4096, None));
    fs::remove_file(&index).unwrap();
    fs::create_dir(&index).unwrap();
    assert!(!lookup(1, Some("trim")));
    fs::remove_dir(&index).unwrap();
    assert!(lookup(4096, None));
}
