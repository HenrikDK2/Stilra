/// Overwrites the inline value of little-endian `tag` in the first directory.
pub fn patch_tag(file: &mut [u8], tag: u16, value: u32) {
    let ifd = u32::from_le_bytes(file[4..8].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes(file[ifd..ifd + 2].try_into().unwrap()) as usize;

    for index in 0..count {
        let entry = ifd + 2 + index * 12;

        if u16::from_le_bytes(file[entry..entry + 2].try_into().unwrap()) == tag {
            let long = u16::from_le_bytes(file[entry + 2..entry + 4].try_into().unwrap()) == 4;
            assert!(long || u16::try_from(value).is_ok(), "TIFF SHORT overflow");
            let bytes = value.to_le_bytes();
            file[entry + 8..entry + if long { 12 } else { 10 }]
                .copy_from_slice(&bytes[..if long { 4 } else { 2 }]);

            return;
        }
    }

    panic!("tag {tag} missing");
}
