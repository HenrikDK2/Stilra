use super::*;

#[test]
fn shm_owner_comm_is_read_once_per_pid() {
    let pid = std::process::id();
    let vmas = parse(
        "7f0000000000-7f0000001000 rw-s 00000000 00:01 77 /memfd:a (deleted)\n\
         7f0000002000-7f0000003000 rw-s 00000000 00:01 77 /memfd:a (deleted)\n",
    );
    let owners = HashMap::from([(77, pid)]);
    let mut comms = HashMap::new();
    let first = class(&vmas, 0, &[], &owners, &mut comms);
    let second = class(&vmas, 1, &[], &owners, &mut comms);

    assert_eq!(first, second);
    assert!(first.starts_with(&format!("shm:client pid {pid} ")));
    assert_eq!(comms.len(), 1);
}
