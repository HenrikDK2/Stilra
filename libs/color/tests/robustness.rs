//! Damaged ICC profiles fail cleanly: no panic, hang or huge allocation.

use stilra_color::IccProfile;
use stilra_test::{AllocationProbe, robustness};

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

fn fixed(value: f32) -> [u8; 4] {
    ((value * 65536.).round() as i32).to_be_bytes()
}

/// Matrix profile with `rXYZ`, `gXYZ`, `bXYZ` and `wtpt` tags.
fn matrix_profile() -> Vec<u8> {
    let colorants = [
        [0.5151, 0.2412, -0.0011],
        [0.2920, 0.6922, 0.0419],
        [0.1571, 0.0666, 0.7841],
        [0.9642, 1.0, 0.8249],
    ];
    let mut profile = vec![0; 128];
    profile[16..20].copy_from_slice(b"RGB ");
    profile[20..24].copy_from_slice(b"XYZ ");
    profile[36..40].copy_from_slice(b"acsp");
    profile.extend(4u32.to_be_bytes());

    for (index, name) in [b"rXYZ", b"gXYZ", b"bXYZ", b"wtpt"].iter().enumerate() {
        profile.extend(*name);
        profile.extend((128 + 4 + 48 + index as u32 * 20).to_be_bytes());
        profile.extend(20u32.to_be_bytes());
    }

    for colorant in colorants {
        profile.extend(b"XYZ \0\0\0\0");

        for value in colorant {
            profile.extend(fixed(value));
        }
    }

    profile
}

#[test]
fn parser_survives_damaged_profiles() {
    robustness("icc", &[&matrix_profile()], |bytes| {
        if let Ok(profile) = IccProfile::parse(bytes) {
            let _ = profile.primaries();
        }
    });
}
