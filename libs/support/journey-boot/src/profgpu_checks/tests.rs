use super::*;

#[test]
fn malformed_samples_cannot_hide_behind_valid_rows() {
    let root = stilra_test::Sandbox::new("samples");
    fs::write(root.join("samples.jsonl"), "{}\n{broken\n").unwrap();
    assert!(samples(root.path()).is_err());
}
