use super::*;

fn set(items: &[usize]) -> BTreeSet<usize> {
    items.iter().copied().collect()
}

#[test]
fn failed_pin_releases_both_locks_for_retry() {
    let temp = crate::testing::TempDir::new("benchmark-locks");
    let paths = ["group", "slot"].map(|name| temp.join(name));
    let take = || {
        paths.each_ref().map(|path| {
            try_lock(path.to_str().unwrap(), Lock::Exclusive)
                .unwrap()
                .unwrap()
        })
    };
    assert!(pin_slot(take(), || Err("pin failed".into())).is_err());
    let retry = take();
    assert!(pin_slot(retry, || Ok(())).is_ok());
}

#[test]
fn cpu_lists_round_trip() {
    assert_eq!(
        parse_cpu_list("4-7,12-15"),
        set(&[4, 5, 6, 7, 12, 13, 14, 15])
    );
    assert_eq!(format_cpu_list(&set(&[0, 8])), "0,8");
}

#[test]
fn slots_skip_the_first_two_cores() {
    let cores: Vec<_> = (0..6).map(|i| set(&[i, i + 6])).collect();
    let allowed: BTreeSet<usize> = (0..12).collect();
    let found = slots(&allowed, &cores);

    assert_eq!(found.len(), 4);
    assert!(
        found
            .values()
            .all(|cpus| !cpus.contains(&0) && !cpus.contains(&1))
    );
}

#[test]
fn small_machine_has_no_slot() {
    let cores: Vec<_> = (0..4).map(|i| set(&[i])).collect();
    assert_eq!(slots(&set(&[0, 1, 2, 3]), &cores).len(), 2);
    assert!(slots(&set(&[0, 1]), &cores).is_empty());
}
