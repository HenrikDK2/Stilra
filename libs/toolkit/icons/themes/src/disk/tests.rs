use super::{Cached, Disk, MAX_DIRS, key};
use crate::load::Raster;
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
};
use stilra_os::file_tree::Stage;

struct Fixture {
    stage: Stage,
    icons: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let stage = Stage::with_prefix(&std::env::temp_dir(), ".icon-disk-").unwrap();
        let icons = stage.path().join("icons");
        fs::create_dir_all(icons.join("theme/16")).unwrap();
        fs::write(icons.join("theme/index.theme"), "[Icon Theme]\n").unwrap();
        fs::write(icons.join("theme/16/a.svg"), "<svg/>").unwrap();
        fs::create_dir_all(stage.path().join("cache")).unwrap();
        Self { stage, icons }
    }

    fn open(&self) -> Disk {
        let mut disk = Disk::open_in(
            &self.stage.path().join("cache"),
            &["theme"],
            std::slice::from_ref(&self.icons),
            &[],
        )
        .unwrap();
        disk.adopt(&[self.icons.join("theme").as_path()]);
        disk
    }

    fn source(&self) -> PathBuf {
        self.icons.join("theme/16/a.svg")
    }

    /// The pack a test wrote.
    fn pack(&self, disk: &Disk) -> PathBuf {
        disk.stamp.clone().unwrap().join(super::PACK_FILE)
    }
}

fn raster() -> Raster {
    Raster {
        side: 2,
        pixels: vec![0xff00_00ff, 0x8000_4000, 0, 0x0102_0304],
    }
}

fn hit(cached: Cached) -> Option<Vec<u32>> {
    match cached {
        Cached::Hit(raster) => Some(raster.pixels),
        _ => None,
    }
}

#[test]
fn rasters_and_misses_survive_a_new_process_until_the_source_changes() {
    let fixture = Fixture::new();
    let wanted = key("a", 2, 1, true);
    fixture.open().put(
        &wanted,
        Some((
            &fixture.source(),
            &raster(),
            &fs::metadata(fixture.source()).unwrap(),
        )),
    );
    fixture.open().put(&key("b", 2, 1, true), None);

    let mut disk = fixture.open();
    assert_eq!(hit(disk.get(&wanted)), Some(raster().pixels));
    assert!(matches!(disk.get(&key("b", 2, 1, true)), Cached::Missing));
    assert!(matches!(disk.get(&key("a", 2, 2, true)), Cached::Unknown));

    fs::write(fixture.source(), "<svg></svg>").unwrap();
    assert!(matches!(disk.get(&wanted), Cached::Unknown));
}

/// A panel asks for the same absent icon again whenever its miss expires.
#[test]
fn an_icon_that_stays_missing_leaves_room_for_new_ones() {
    let fixture = Fixture::new();
    let mut disk = fixture.open();
    let wanted = key("a", 2, 1, true);

    for _ in 0..super::WRITE_BUDGET {
        disk.put(&key("absent", 2, 1, true), None);
    }

    disk.put(
        &wanted,
        Some((
            &fixture.source(),
            &raster(),
            &fs::metadata(fixture.source()).unwrap(),
        )),
    );
    disk.flush();
    assert_eq!(hit(fixture.open().get(&wanted)), Some(raster().pixels));
}

#[test]
fn a_newly_installed_theme_starts_a_new_stamp() {
    let fixture = Fixture::new();
    let wanted = key("a", 2, 1, true);
    fixture.open().put(
        &wanted,
        Some((
            &fixture.source(),
            &raster(),
            &fs::metadata(fixture.source()).unwrap(),
        )),
    );

    fs::create_dir(fixture.icons.join("other")).unwrap();
    let mut disk = fixture.open();
    assert!(matches!(disk.get(&wanted), Cached::Unknown));
}

#[test]
fn corrupt_shared_or_linked_entries_fall_back() {
    let fixture = Fixture::new();
    let wanted = key("a", 2, 1, true);
    let mut disk = fixture.open();
    disk.put(
        &wanted,
        Some((
            &fixture.source(),
            &raster(),
            &fs::metadata(fixture.source()).unwrap(),
        )),
    );
    disk.flush();
    let pack = fixture.pack(&disk);
    let good = fs::read(&pack).unwrap();
    let fresh = |key: &str| fixture.open().get(key);

    let truncated = &good[..good.len() - 1];
    let mut magic = good.clone();
    magic[0] ^= 1;
    let mut pixels = good.clone();
    *pixels.last_mut().unwrap() ^= 1;
    let mut entry_magic = good.clone();
    entry_magic[8 + 20] ^= 1;
    for bad in [truncated, &magic[..], &entry_magic[..], &[][..]] {
        fs::write(&pack, bad).unwrap();
        assert!(matches!(fresh(&wanted), Cached::Unknown));
    }

    fs::write(&pack, &pixels).unwrap();
    assert!(hit(fresh(&wanted)).is_some_and(|found| found != raster().pixels));
    fs::write(&pack, &good).unwrap();
    assert_eq!(hit(fresh(&wanted)), Some(raster().pixels));
    assert!(matches!(fresh(&key("b", 2, 1, true)), Cached::Unknown));

    fs::set_permissions(&pack, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(fresh(&wanted), Cached::Unknown));

    let elsewhere = fixture.stage.path().join("elsewhere");
    fs::write(&elsewhere, &good).unwrap();
    fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o600)).unwrap();
    fs::remove_file(&pack).unwrap();
    symlink(&elsewhere, &pack).unwrap();
    assert!(matches!(fresh(&wanted), Cached::Unknown));
}

#[test]
fn directories_open_to_others_disable_the_cache() {
    let fixture = Fixture::new();
    let disk = fixture.open();
    let scope = disk.scope.clone();
    assert_eq!(mode(&scope), 0o700);

    fs::set_permissions(&scope, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        Disk::open_in(
            &fixture.stage.path().join("cache"),
            &["theme"],
            std::slice::from_ref(&fixture.icons),
            &[],
        )
        .is_none()
    );
}

#[test]
fn entries_are_private() {
    let fixture = Fixture::new();
    let mut disk = fixture.open();
    disk.put(
        &key("a", 2, 1, true),
        Some((
            &fixture.source(),
            &raster(),
            &fs::metadata(fixture.source()).unwrap(),
        )),
    );
    disk.flush();
    assert_eq!(mode(&fixture.pack(&disk)), 0o600);
    assert_eq!(mode(disk.stamp.as_ref().unwrap()), 0o700);
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn long_search_paths_skip_the_cache() {
    let fixture = Fixture::new();
    let dirs: Vec<PathBuf> = (0..=MAX_DIRS)
        .map(|index| fixture.icons.join(index.to_string()))
        .collect();
    let cache = fixture.stage.path().join("cache");
    assert!(Disk::open_in(&cache, &["theme"], &dirs, &[]).is_none());
    assert!(Disk::open_in(&cache, &["theme"], &dirs[1..], &[]).is_some());
}

#[test]
fn expired_or_future_misses_allow_searching_nested_directories_again() {
    let mut bytes = super::entry::encode("nested", None).unwrap();
    for timestamp in [1_u64, u64::MAX] {
        bytes[12..20].copy_from_slice(&timestamp.to_le_bytes());
        assert!(super::entry::decode(&bytes, "nested").is_none());
    }
}

#[test]
fn open_resolver_sees_its_own_entries_before_and_after_publication() {
    let fixture = Fixture::new();
    let mut disk = fixture.open();
    assert!(matches!(disk.get("doc"), Cached::Unknown));
    disk.put(
        "doc",
        Some((
            &fixture.source(),
            &raster(),
            &fs::metadata(fixture.source()).unwrap(),
        )),
    );
    assert_eq!(hit(disk.get("doc")), Some(raster().pixels));
    disk.write_later();
    assert_eq!(hit(disk.get("doc")), Some(raster().pixels));
    fs::remove_file(fixture.source()).unwrap();
    assert!(matches!(disk.get("doc"), Cached::Unknown));
}

#[test]
fn replacing_a_source_before_flush_does_not_bless_old_pixels() {
    let fixture = Fixture::new();
    let mut disk = fixture.open();
    disk.put(
        "doc",
        Some((
            &fixture.source(),
            &raster(),
            &fs::metadata(fixture.source()).unwrap(),
        )),
    );
    fs::write(fixture.source(), "<svg></svg>").unwrap();
    disk.flush();
    assert!(matches!(fixture.open().get("doc"), Cached::Unknown));
}

#[test]
fn replacing_a_source_before_insertion_cannot_stamp_old_pixels() {
    let fixture = Fixture::new();
    let path = fixture.source();
    fs::write(
        &path,
        "<svg width='2' height='2'><rect width='2' height='2'/></svg>",
    )
    .unwrap();
    let (pixels, stamp) = crate::load::load_stamped(&path, 2).unwrap();
    let replacement = path.with_extension("new");
    fs::write(&replacement, "<svg width='2' height='2'/>").unwrap();
    fs::rename(replacement, &path).unwrap();
    let mut disk = fixture.open();
    disk.put("old", Some((&path, &pixels, &stamp)));
    disk.flush();
    assert!(matches!(fixture.open().get("old"), Cached::Unknown));
}

#[test]
fn concurrent_background_writers_merge_under_the_same_directory_lock() {
    let fixture = Fixture::new();
    let mut a = fixture.open();
    let mut b = fixture.open();
    let stamp = a.stamp.clone().unwrap();
    super::private_dir(&stamp).unwrap();
    let guard = stilra_sys::fs::open_directory(&stamp).unwrap();
    guard.lock().unwrap();
    for (disk, key) in [(&mut a, "a"), (&mut b, "b")] {
        disk.put(
            key,
            Some((
                &fixture.source(),
                &raster(),
                &fs::metadata(fixture.source()).unwrap(),
            )),
        );
        disk.write_later();
        assert!(disk.writer.is_some());
    }

    assert!(!fixture.pack(&a).exists());
    drop(guard);
    drop((a, b));
    let mut reopened = fixture.open();
    for key in ["a", "b"] {
        assert_eq!(hit(reopened.get(key)), Some(raster().pixels));
    }
}

#[test]
fn pruning_keeps_unrelated_directories() {
    let fixture = Fixture::new();
    let root = fixture.stage.path();
    fs::create_dir(root.join("000000000000000f")).unwrap();
    super::prune(root, "000000000000000e");
    assert!(!root.join("000000000000000f").exists());
    assert!(fixture.source().exists());
}
