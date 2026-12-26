pub const QUERIES: [&str; 5] = ["img_2", "2026_0", "2026_00", "2026_003", "2026_00"];

pub fn duplicate_name(index: usize) -> String {
    format!("IMG_2026_{:07}.jpg", index / 2)
}
