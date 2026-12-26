use super::*;

#[test]
fn expired_outer_deadline_prevents_nested_work() {
    assert_eq!(
        remaining(Instant::now()).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
}
