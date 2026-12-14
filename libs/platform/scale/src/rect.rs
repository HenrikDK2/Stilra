//! Integer screen rectangles and their set operations.

/// Axis-aligned rectangle in screen pixels.
///
/// `w` or `h` at or below zero makes the rectangle empty. `clip`, `union`
/// and `subtract` saturate right and bottom edges near `i32` limits.
///
/// ```text
/// use stilra_scale::Rect;
///
/// let area = Rect::new(0, 0, 20, 10);
/// let exposed = area.subtract(Rect::new(0, 0, 15, 10));
/// assert_eq!(exposed.as_slice(), &[Rect::new(15, 0, 5, 10)]);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// True when the rectangle covers no pixels.
    pub fn is_empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    /// Intersection with `bounds`. No overlap gives a zero width or height
    /// at the clamped origin.
    pub fn clip(self, bounds: Self) -> Self {
        let x = self.x.max(bounds.x);
        let y = self.y.max(bounds.y);
        let right = self.right().min(bounds.right());
        let bottom = self.bottom().min(bounds.bottom());

        Self::new(
            x,
            y,
            right.saturating_sub(x).max(0),
            bottom.saturating_sub(y).max(0),
        )
    }

    /// Shrinks the rectangle by `border` on every side; negative borders expand it.
    /// Coordinates and sizes saturate at their representable limits.
    pub fn inset_by(self, border: i32) -> Self {
        let extent =
            |size| (i64::from(size) - 2 * i64::from(border)).clamp(0, i64::from(i32::MAX)) as i32;
        Self::new(
            self.x.saturating_add(border),
            self.y.saturating_add(border),
            extent(self.w),
            extent(self.h),
        )
    }

    /// Smallest rectangle containing both operands.
    ///
    /// An empty operand contributes nothing: if `self` is empty the result is
    /// `other` (even when `other` is empty too), and if only `other` is empty
    /// the result is `self`. For example, the union of (0, 0, 10, 10) and
    /// (20, 5, 10, 10) is (0, 0, 30, 15).
    pub fn union(self, other: Rect) -> Rect {
        if self.is_empty() {
            return other;
        }

        if other.is_empty() {
            return self;
        }

        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());

        Rect::new(x, y, right.saturating_sub(x), bottom.saturating_sub(y))
    }

    /// Parts of `self` not covered by `cut`, as up to four disjoint,
    /// non-empty rectangles.
    ///
    /// Without overlap the result is `self` alone, or nothing when `self` is
    /// empty. With overlap the pieces come in this order, each only when
    /// non-empty: the full-width band above the cut, the full-width band
    /// below it, then the parts left and right of the cut within its rows.
    /// For example, cutting (2, 2, 2, 2) out of (0, 0, 6, 6) leaves
    /// (0, 0, 6, 2), (0, 4, 6, 2), (0, 2, 2, 2) and (4, 2, 2, 2).
    ///
    /// Matches the piece order and empty-piece filtering of the compositor
    /// damage region.
    pub fn subtract(self, cut: Rect) -> Remainder {
        let mut remainder = Remainder::default();
        let overlap = self.clip(cut);

        if overlap.w == 0 || overlap.h == 0 {
            remainder.push(self);
            return remainder;
        }

        let above = Rect::new(self.x, self.y, self.w, overlap.y - self.y);
        let below = Rect::new(
            self.x,
            overlap.bottom(),
            self.w,
            self.bottom().saturating_sub(overlap.bottom()),
        );
        let left = Rect::new(self.x, overlap.y, overlap.x - self.x, overlap.h);
        let right = Rect::new(
            overlap.right(),
            overlap.y,
            self.right().saturating_sub(overlap.right()),
            overlap.h,
        );

        for piece in [above, below, left, right] {
            remainder.push(piece);
        }

        remainder
    }

    fn right(self) -> i32 {
        self.x.saturating_add(self.w)
    }

    fn bottom(self) -> i32 {
        self.y.saturating_add(self.h)
    }
}

/// Up to four non-empty rectangles left by [`Rect::subtract`], stored inline
/// so subtraction never allocates.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Remainder {
    pieces: [Rect; 4],
    /// Number of leading valid entries in `pieces`.
    len: usize,
}

impl Remainder {
    /// The remaining rectangles, in the order documented on `Rect::subtract`.
    pub fn as_slice(&self) -> &[Rect] {
        &self.pieces[..self.len]
    }

    /// Stores `piece` unless it is empty.
    fn push(&mut self, piece: Rect) {
        if piece.is_empty() {
            return;
        }

        self.pieces[self.len] = piece;
        self.len += 1;
    }
}

impl IntoIterator for Remainder {
    type Item = Rect;
    type IntoIter = std::iter::Take<std::array::IntoIter<Rect, 4>>;

    fn into_iter(self) -> Self::IntoIter {
        self.pieces.into_iter().take(self.len)
    }
}
