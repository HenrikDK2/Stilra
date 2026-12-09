use stilra_color::IccProfile;

#[test]
fn rejects_garbage() {
    assert!(IccProfile::parse(&[]).is_err());
    assert!(IccProfile::parse(&[0; 200]).is_err());
}
