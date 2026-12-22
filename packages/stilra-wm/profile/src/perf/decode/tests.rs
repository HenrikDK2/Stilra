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

#[test]
fn cut_output_drops_the_unfinished_sample_and_says_what_is_missing() {
    let text = "wm 1/2 3.000000004: 997 software/cpu-clock/u:\n\
                \t abc main (/bin/wm+0x1c)\n\
                \n\
                wm 1/2 3.000000009: 997 software/cpu-clock/u:\n\
                \t abc ma";
    let (_, _, rows) = selected_samples(whole_samples(text), &HashSet::new(), "cpu");
    assert_eq!(rows.len(), 1);
    assert_eq!(
        cut_reason("'perf' printed more than 64 MiB", &rows),
        "'perf' printed more than 64 MiB: stacks after monotonic 3000000004 ns are missing"
    );
    assert_eq!(whole_samples("wm 1/2 3.0"), "");
    assert_eq!(cut_reason("cut", &[]), "cut: its stacks are missing");
}
