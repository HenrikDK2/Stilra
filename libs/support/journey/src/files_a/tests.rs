use super::listing::Listing;
use super::*;
#[test]
fn empty_or_clipped_regions_do_not_match() {
    let frame = Frame {
        width: 2,
        height: 2,
        bgra: vec![0; 16],
    };
    for rect in [[2, 0, 1, 1], [0, 0, 0, 1], [1, 1, 2, 2]] {
        assert!(!same(&frame, rect, &frame, rect));
        assert!(!same_within(&frame, [0, 0, 2, 2], &frame, rect, 1));
    }

    assert!(same(&frame, [0, 0, 1, 1], &frame, [1, 1, 1, 1]));
}
#[test]
fn log_cursor_keeps_split_lines_and_original_byte_offsets() {
    let mut cursor = Listing::default();
    let mut log = std::io::Cursor::new(b"\xff\nfiles-listed path=x\nfiles-pre".to_vec());
    assert!(!cursor.advance(&mut log, "files-listed ", "path=x"));
    log.get_mut()
        .extend_from_slice(b"sented\nfiles-presented\n");
    assert!(cursor.advance(&mut log, "files-listed ", "path=x"));
    assert_eq!(
        cursor.consumed,
        b"\xff\nfiles-listed path=x\nfiles-presented\n".len() as u64
    );
}

#[test]
fn growing_log_matches_across_poll_boundaries() {
    let mut tail = Vec::new();
    assert!(!listing::contains_new(
        &mut &b"older\nfil"[..],
        &mut tail,
        b"files"
    ));
    assert!(listing::contains_new(&mut &b"es"[..], &mut tail, b"files"));
    tail.clear();
    assert!(!listing::acknowledged(
        &mut &b"irrelevant\nfiles-fr"[..],
        &mut tail
    ));
    assert!(listing::acknowledged(&mut &b"ame 12"[..], &mut tail));
}
