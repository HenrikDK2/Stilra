/// Decode Linux's packed device number from stat or a device service into [major, minor].
pub const fn device_number(device: u64) -> [u32; 2] {
    [
        (((device >> 8) & 0x0fff) | ((device >> 32) & 0xffff_f000)) as u32,
        ((device & 0xff) | ((device >> 12) & 0xffff_ff00)) as u32,
    ]
}

#[test]
fn device_number_decodes_independent_low_and_high_fields() {
    for (device, major, minor) in [
        (0, 0, 0),
        (0x0001_23ab, 0x123, 0xab),
        (0x5678_9000_0000_0000, 0x5678_9000, 0),
        (0x0000_0abc_def0_0000, 0, 0xabcd_ef00),
        (0x5678_9abc_def1_23ab, 0x5678_9123, 0xabcd_efab),
        (u64::MAX, u32::MAX, u32::MAX),
    ] {
        assert_eq!(device_number(device), [major, minor], "{device:#018x}");
    }
}
