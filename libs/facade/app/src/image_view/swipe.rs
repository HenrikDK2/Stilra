//! Wheel and touchpad scroll as image navigation.

/// Pixels a touchpad swipe has to travel before it flips an image.
const SWIPE: f64 = 40.0;

/// Folds one scroll frame into `total`; `Some(true)` flips to the next image, `Some(false)` to
/// the previous one. Wheel notches flip one image each; a swipe flips one per gesture, so a
/// long swipe never skips through the folder.
pub(super) fn flip(total: &mut f64, vertical: f64, notches: f64, stopped: bool) -> Option<bool> {
    if stopped {
        *total = 0.0;
        return None;
    }

    let amount = if notches != 0.0 {
        *total = 0.0;
        notches.signum() * SWIPE
    } else {
        vertical
    };

    if amount == 0.0 || total.abs() >= SWIPE && total.signum() == amount.signum() {
        return None;
    }

    if total.signum() != amount.signum() {
        *total = 0.0;
    }

    *total += amount;

    (total.abs() >= SWIPE).then_some(*total > 0.0)
}
