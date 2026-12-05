/// Index of a source pixel in an image rotated or mirrored by an EXIF tag.
pub(crate) fn index(
    orientation: u8,
    size: (usize, usize),
    x: usize,
    y: usize,
    output_width: usize,
) -> usize {
    let (width, height) = size;

    let (column, row) = match orientation {
        2 => (width - 1 - x, y),
        3 => (width - 1 - x, height - 1 - y),
        4 => (x, height - 1 - y),
        5 => (y, x),
        6 => (height - 1 - y, x),
        7 => (height - 1 - y, width - 1 - x),
        8 => (y, width - 1 - x),
        _ => (x, y),
    };

    row * output_width + column
}
