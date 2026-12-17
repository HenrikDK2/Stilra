use super::imports::{Seen, worth_holding};
use super::*;

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}

#[stilra_unit::test]
fn small_and_ten_bit_images_copy_on_the_cpu() {
    assert!(worth_holding(false, 128, 128));
    assert!(!worth_holding(false, 128, 127));
    assert!(!worth_holding(false, 0, 4096));
    assert!(!worth_holding(true, 4096, 4096));
    // No overflow at the largest sizes a buffer can claim.
    assert!(worth_holding(false, u32::MAX, u32::MAX));
}

#[stilra_unit::test]
fn a_buffer_is_imported_on_its_second_commit() {
    use Seen::{Committed, Prepared};

    // Applied without preparation: the second apply imports.
    assert_eq!(Seen::again(None, false), (Committed, false));
    assert_eq!(Seen::again(Some(Committed), false), (Committed, true));

    // Prepared then applied is one commit; the next preparation is the second.
    assert_eq!(Seen::again(None, true), (Prepared, false));
    assert_eq!(Seen::again(Some(Prepared), false), (Committed, false));
    assert_eq!(Seen::again(Some(Committed), true), (Committed, true));

    // A first commit whose copy ran off the loop never applies here: the second
    // preparation still counts as the second commit.
    assert_eq!(Seen::again(Some(Prepared), true), (Committed, true));
}

#[stilra_unit::test]
fn long_damage_lists_merge_into_their_bounds() {
    let bounds = rect(0, 0, 100, 100);
    let mut short: Vec<Rect> = (0..DAMAGE_LIMIT as i32).map(|i| rect(i, i, 1, 1)).collect();
    let kept = short.clone();

    bound_damage(&mut short, bounds);
    assert_eq!(short, kept);

    let mut long: Vec<Rect> = (0..=DAMAGE_LIMIT as i32)
        .map(|i| rect(i * 4, i, 2, 1))
        .collect();

    bound_damage(&mut long, bounds);
    assert_eq!(long, [rect(0, 0, 100, DAMAGE_LIMIT as i32 + 1)]);
}

#[stilra_unit::test]
fn unwritten_buffers_back_off_to_a_bound() {
    use super::miss::{UNWRITTEN_RETRY_MAX_NS, UNWRITTEN_RETRY_NS, next_backoff};

    assert_eq!(next_backoff(UNWRITTEN_RETRY_NS), 2 * UNWRITTEN_RETRY_NS);
    assert_eq!(next_backoff(0), UNWRITTEN_RETRY_NS);
    assert_eq!(next_backoff(UNWRITTEN_RETRY_MAX_NS), UNWRITTEN_RETRY_MAX_NS);
    assert_eq!(next_backoff(u64::MAX), UNWRITTEN_RETRY_MAX_NS);
}
