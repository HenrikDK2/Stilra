//! POD builder output decodes back to the same values.

use stilra_pipewire::Error;
use stilra_pipewire::pod::{Builder, Pod};

fn encode(write: impl FnOnce(&mut Builder)) -> Vec<u8> {
    let mut buffer = Vec::new();
    let mut builder = Builder::new(&mut buffer);
    write(&mut builder);
    builder.finish().expect("builder error");

    buffer
}

#[test]
fn typed_access_rejects_other_types() {
    let bytes = encode(|builder| builder.int(1));
    let pod = Pod::parse(&bytes).unwrap();

    assert_eq!(pod.as_id(), Err(Error::UnexpectedType));
    assert_eq!(pod.as_long(), Err(Error::UnexpectedType));
    assert_eq!(pod.as_string(), Err(Error::UnexpectedType));
    assert!(pod.as_struct().is_err());
    assert!(pod.as_object().is_err());
    assert!(pod.as_array().is_err());
    assert!(pod.as_choice().is_err());
}
