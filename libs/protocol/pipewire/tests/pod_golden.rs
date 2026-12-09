//! Byte-exact encodings computed by hand from `spa/pod/pod.h`, plus dict
//! and builder error handling.

use stilra_pipewire::Error;
use stilra_pipewire::pod::{Builder, MAX_DEPTH, MAX_POD_SIZE, Pod};

fn encode(write: impl FnOnce(&mut Builder)) -> Vec<u8> {
    let mut buffer = Vec::new();
    let mut builder = Builder::new(&mut buffer);
    write(&mut builder);
    builder.finish().expect("builder error");

    buffer
}

#[test]
fn dict_with_bad_count_fails() {
    for count in [-1, 1025, i32::MAX, 2] {
        let bytes = encode(|builder| {
            let fields = builder.push_struct();
            builder.int(count);
            builder.string("only-key");
            builder.pop(fields);
        });

        let mut fields = Pod::parse(&bytes).unwrap().as_struct().unwrap();
        assert!(fields.next_dict().is_err(), "count {count}");
    }
}

#[test]
fn builder_reports_misuse() {
    let mut buffer = Vec::new();
    let mut builder = Builder::new(&mut buffer);
    let _open = builder.push_struct();
    assert_eq!(builder.finish(), Err(Error::State("unclosed pod frame")));

    let mut builder = Builder::new(&mut buffer);
    let outer = builder.push_struct();
    let inner = builder.push_struct();
    builder.pop(outer);
    builder.pop(inner);
    assert!(matches!(builder.finish(), Err(Error::State(_))));

    let mut builder = Builder::new(&mut buffer);
    builder.bytes(&vec![0; MAX_POD_SIZE + 1]);
    assert_eq!(builder.finish(), Err(Error::TooLarge));

    let mut builder = Builder::new(&mut buffer);
    let frames: Vec<_> = (0..=MAX_DEPTH).map(|_| builder.push_struct()).collect();
    frames
        .into_iter()
        .rev()
        .for_each(|frame| builder.pop(frame));
    assert_eq!(builder.finish(), Err(Error::TooDeep));
}
