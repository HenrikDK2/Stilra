use super::*;
use crate::file_tree::Stage;
use std::{
    cell::Cell,
    fs,
    os::{fd::OwnedFd, unix::fs::FileExt},
};

const MIB: u64 = 1024 * 1024;

struct Fixture {
    stage: Stage,
    input: File,
}

impl Fixture {
    fn new(length: u64, stored: &[(u64, &[u8])]) -> Self {
        let stage = Stage::with_prefix(&std::env::temp_dir(), ".contents-test-").unwrap();
        let path = stage.path().join("input");
        let input = File::create(&path).unwrap();
        input.set_len(length).unwrap();
        for (offset, bytes) in stored {
            input.write_all_at(bytes, *offset).unwrap();
        }
        let input = File::open(path).unwrap();
        Self { stage, input }
    }

    fn copy(&mut self, options: &CopyOptions) -> (File, u64) {
        let path = self.stage.path().join("output");
        let covered = Cell::new(0);
        copy_contents(
            &mut self.input,
            &mut File::create(&path).unwrap(),
            options,
            &|bytes| {
                covered.set(covered.get() + bytes);
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(
            fs::read(&path).unwrap(),
            fs::read(self.stage.path().join("input")).unwrap()
        );
        (File::open(path).unwrap(), covered.get())
    }
}

fn stored(file: &File) -> u64 {
    file.metadata().unwrap().blocks() * 512
}

#[test]
fn holes_stay_unwritten_and_still_count_as_progress() {
    let stored_parts: [(u64, &[u8]); 2] = [(5 * MIB, b"middle"), (20 * MIB, b"later")];
    let mut fixture = Fixture::new(40 * MIB + 3, &stored_parts);
    assert!(stored(&fixture.input) < MIB, "this filesystem keeps holes");

    let (output, covered) = fixture.copy(&CopyOptions::default());

    assert_eq!(output.metadata().unwrap().len(), 40 * MIB + 3);
    assert_eq!(covered, 40 * MIB + 3);
    assert!(stored(&output) < MIB, "{} bytes stored", stored(&output));
}

#[test]
fn synchronized_copies_keep_every_byte() {
    let content: Vec<u8> = (0..20 * MIB + 5).map(|at| (at % 251) as u8).collect();
    let mut fixture = Fixture::new(0, &[(0, &content), (60 * MIB, b"end")]);

    let (_, covered) = fixture.copy(&CopyOptions::default().removable());

    assert_eq!(covered, 60 * MIB + 3);
}

#[test]
fn a_file_that_is_one_hole_keeps_its_length() {
    let (output, covered) = Fixture::new(3 * MIB, &[]).copy(&CopyOptions::default());

    assert_eq!((stored(&output), covered), (0, 3 * MIB));
}

#[test]
fn sequential_copies_need_only_plain_writes() {
    let mut fixture = Fixture::new(3 * MIB, &[(MIB, b"data")]);
    let (mut reader, writer) = io::pipe().unwrap();
    let received = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).map(|_| bytes)
    });

    // A pipe has neither a length nor a position.
    let mut output = File::from(OwnedFd::from(writer));
    let options = CopyOptions::default().sequential();
    copy_contents(&mut fixture.input, &mut output, &options, &|_| Ok(())).unwrap();
    drop(output);

    let expected = fs::read(fixture.stage.path().join("input")).unwrap();
    assert!(received.join().unwrap().unwrap() == expected);
}

#[test]
fn a_destination_that_cannot_be_lengthened_receives_zeros() {
    // This device refuses a new length but takes every write.
    let mut device = File::options().write(true).open("/dev/null").unwrap();
    assert!(device.set_len(MIB).is_err());
    let covered = Cell::new(0);
    extend(&mut device, 0, MIB, MIB, &|bytes| {
        covered.set(bytes);
        Ok(())
    })
    .unwrap();
    assert_eq!(covered.get(), MIB);

    let path = Fixture::new(0, &[]).stage.preserve().join("output");
    fs::write(&path, b"abc").unwrap();
    let mut output = File::options().write(true).open(&path).unwrap();
    write_zeros(&mut output, 3, 4).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"abc\0\0\0\0");
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn a_hole_can_be_cancelled_part_way() {
    let fixture = Fixture::new(0, &[]);
    let mut output = File::create(fixture.stage.path().join("output")).unwrap();
    let steps = Cell::new(0);

    let result = extend(&mut output, 0, 1000 * MIB, MIB, &|_| {
        steps.set(steps.get() + 1);
        Err(io::ErrorKind::Interrupted.into())
    });

    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert_eq!(steps.get(), 1);
    assert_eq!(output.metadata().unwrap().len(), HOLE_CHUNKS * MIB);
}
