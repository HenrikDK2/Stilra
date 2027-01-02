//! Recording held writes, including the transfer from a refused GPU copy to the CPU.
use super::{Pending, Rect, Result};

pub(super) fn copy<B: PartialEq>(
    pending: &mut Pending<B, Rect>,
    mut write: impl FnMut(&B, Rect, bool) -> Result<bool>,
    keep_for_frame: impl FnOnce(&B),
    use_cpu: impl FnOnce(&mut B),
) -> Result<()> {
    let Some((mut buffer, mut damage)) = pending.take() else {
        return Ok(());
    };

    let mut recorded = false;
    let mut result = Ok(true);
    for (index, &rect) in damage.iter().enumerate() {
        let overlap = damage[..index]
            .iter()
            .any(|earlier| !earlier.clip(rect).is_empty());
        result = write(&buffer, rect, overlap);
        if !matches!(result, Ok(true)) {
            break;
        }

        recorded = true;
    }

    if recorded {
        keep_for_frame(&buffer);
    }

    if !matches!(result, Ok(true)) {
        if matches!(result, Ok(false)) {
            use_cpu(&mut buffer);
        }

        drop(pending.commit(buffer, damage, 0));
    } else {
        // The list's storage serves the next hold.
        damage.clear();
        *pending.damage_mut() = damage;
    }
    result.map(drop)
}

#[cfg(test)]
#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn one_texture_mismatch_keeps_its_hold_without_aborting_other_uploads() {
    let first = Rect::new(0, 0, 8, 8);
    let second = Rect::new(4, 4, 8, 8);
    let mut refused = Pending::default();
    let mut unrelated = Pending::default();
    refused.commit(("client one", false), [first, second], 10);
    unrelated.commit(("client two", false), [first], 10);

    let mut frame = Vec::new();
    let result = copy(
        &mut refused,
        |_, _, overlap| Ok(!overlap),
        |buffer| frame.push(buffer.0),
        |buffer| buffer.1 = true,
    );
    result.unwrap();
    assert_eq!(refused.held(), Some(&("client one", true)));
    assert_eq!(refused.damage_mut(), &[first, second]);
    assert_eq!(refused.since_ns(), Some(0));

    copy(
        &mut unrelated,
        |_, _, _| Ok(true),
        |buffer| frame.push(buffer.0),
        |_| unreachable!(),
    )
    .unwrap();
    assert!(!unrelated.is_held());
    assert_eq!(frame, ["client one", "client two"]);
}
