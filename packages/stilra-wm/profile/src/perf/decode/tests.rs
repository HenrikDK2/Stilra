use super::*;

#[test]
fn samples_decode_leaf_first() {
    let aliases: HashSet<String> = ["/bin/wm".to_owned()].into();
    let text = "wm 1/2 3.000000004: 997 software/cpu-clock/u:\n\
                \t abc main (/bin/wm+0x1c)\n\
                \t def abc (/lib/other.so)\n\
                \n";
    let rows = samples(text.split_inclusive('\n'), &aliases);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].timestamp_ns, 3_000_000_004);
    assert_eq!(rows[0].leaf_first[0].function, "main");
    assert_eq!(rows[0].leaf_first[0].offset, Some(0x1c));
    assert_eq!(rows[0].leaf_first[1].function, "[unknown]");
}
