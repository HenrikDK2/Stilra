//! Pool copies ask a file for an `RWF_NOWAIT` read at most once when it refuses them, and
//! copy the same bytes either way.
use super::{Mapping, anonymous_file, scatter::refuses_nowait};

const ROW: usize = 64;
const ROWS: usize = 8;
const LEN: usize = ROW * ROWS;

fn pool() -> (std::fs::File, Mapping, Vec<u8>) {
    let file = anonymous_file().unwrap();
    let bytes: Vec<u8> = (0..LEN).map(|index| (index * 7) as u8).collect();
    file.set_len(LEN as u64).unwrap();
    std::os::unix::fs::FileExt::write_all_at(&file, &bytes, 0).unwrap();
    let map = Mapping::new(&file, LEN).unwrap();

    (file, map, bytes)
}

#[test]
fn packed_bands_remember_a_refused_cached_read() {
    let (file, map, bytes) = pool();
    let refuses = refuses_nowait(&file);
    assert!(!map.cached_reads_refused(), "nothing asked yet");

    for _ in 0..2 {
        let (mut a, mut b, mut c) = (vec![0; 100], vec![0; 200], vec![0; LEN - 300]);
        assert!(map.copy_packed_bands(&file, 0, [&mut a, &mut b, &mut c]));
        assert_eq!([a, b, c].concat(), bytes);
        assert_eq!(map.cached_reads_refused(), refuses);
    }
}

#[test]
fn scattered_rows_remember_a_refused_cached_read() {
    let (file, map, bytes) = pool();
    let refuses = refuses_nowait(&file);

    for _ in 0..2 {
        let mut copy = vec![0; LEN];
        let rows = copy
            .as_chunks_mut::<ROW>()
            .0
            .iter_mut()
            .map(|row| row.split_at_mut(10))
            .map(|(left, right)| [left, right, &mut [][..]]);
        assert!(map.scatter_rows(&file, 0, ROW, ROW, rows));
        assert_eq!(copy, bytes);
        assert_eq!(map.cached_reads_refused(), refuses);
    }
}
