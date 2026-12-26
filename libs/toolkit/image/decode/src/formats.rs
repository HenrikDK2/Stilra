use std::path::Path;

/// Still formats [`decode`](crate::decode) reads: a name to show and its file extensions.
/// The decoder looks at the content; these choose which files to offer.
pub const FORMATS: &[(&str, &[&str])] = &[
    ("PNG", &["png"]),
    ("JPEG", &["jpg", "jpeg", "jpe", "jfif"]),
    ("GIF", &["gif"]),
    ("BMP", &["bmp"]),
    ("ICO", &["ico"]),
    ("WebP", &["webp"]),
    ("TIFF", &["tiff", "tif"]),
    ("Portable anymap", &["pnm", "pbm", "pgm", "ppm"]),
];

/// Whether the path has the extension of a format in [`FORMATS`].
///
/// ```
/// use stilra_image_decode::supported_path;
/// assert!(supported_path("photo.JPG".as_ref()));
/// assert!(!supported_path("drawing.svg".as_ref()));
/// ```
pub fn supported_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            FORMATS
                .iter()
                .flat_map(|(_, extensions)| *extensions)
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}
