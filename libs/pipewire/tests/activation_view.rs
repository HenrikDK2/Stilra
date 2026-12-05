//! Activation view bounds, version gate, scheduling status changes, byte
//! word access and `spa_io_buffers` writes.

use stilra_pipewire::Error;
use stilra_pipewire::abi::{activation, status};
use stilra_pipewire::activation::Activation;
use stilra_pipewire::shm::{SharedWords, io_buffers};

fn driver_region() -> Vec<u8> {
    let mut region = vec![0; activation::SIZE];
    region.store_u32(activation::SERVER_VERSION, 1).unwrap();

    region
}

#[test]
fn activate_and_deactivate_move_own_status() {
    let mut own = driver_region();
    let mut view = Activation::new(own.as_mut_slice(), 0).unwrap();

    view.set_client_version().unwrap();
    view.activate().unwrap();
    assert_eq!(view.client_version().unwrap(), 1);
    assert_eq!(view.status().unwrap(), activation::STATUS_FINISHED);

    assert!(
        !view.deactivate().unwrap(),
        "finished cycle needs no peer trigger"
    );
    assert_eq!(view.status().unwrap(), activation::STATUS_INACTIVE);
}

#[test]
fn version_gate_rejects_other_server_versions() {
    let mut region = driver_region();
    assert_eq!(
        Activation::new(region.as_mut_slice(), 0)
            .unwrap()
            .check_version(),
        Ok(())
    );

    region.store_u32(activation::SERVER_VERSION, 0).unwrap();
    let error = Activation::new(region.as_mut_slice(), 0)
        .unwrap()
        .check_version();

    assert!(matches!(
        error,
        Err(Error::VersionMismatch {
            expected: 1,
            found: 0,
            ..
        })
    ));
}

#[test]
fn activation_view_rejects_short_and_misaligned_regions() {
    let mut short = vec![0; activation::SIZE - 1];
    let mut padded = vec![0; activation::SIZE + 8];

    assert!(matches!(
        Activation::new(short.as_mut_slice(), 0),
        Err(Error::OutOfBounds { .. })
    ));
    assert!(matches!(
        Activation::new(padded.as_mut_slice(), 4),
        Err(Error::Misaligned { .. })
    ));
    assert!(matches!(
        Activation::new(padded.as_mut_slice(), usize::MAX - 7),
        Err(Error::OutOfBounds { .. })
    ));
    assert!(Activation::new(padded.as_mut_slice(), 8).is_ok());
}

#[test]
fn byte_words_fail_closed() {
    let mut bytes = [0u8; 16];

    assert!(matches!(bytes.load_u64(4), Err(Error::Misaligned { .. })));
    assert!(matches!(bytes.load_u32(16), Err(Error::OutOfBounds { .. })));
    assert!(matches!(
        bytes.store_u32(usize::MAX, 1),
        Err(Error::OutOfBounds { .. })
    ));
    assert_eq!(bytes.fetch_sub_u32(0, 1), Ok(0));
    assert_eq!(bytes.load_u32(0), Ok(u32::MAX));
}

#[test]
fn io_buffers_publish_and_read() {
    let mut region = vec![0u8; 16];

    io_buffers::publish(region.as_mut_slice(), 8, 3).unwrap();
    assert_eq!(region[8..], [2, 0, 0, 0, 3, 0, 0, 0]);

    let published = io_buffers::read(region.as_slice(), 8).unwrap();
    assert!(published.has_data());
    assert!(!published.needs_data());

    region.store_u32(8, status::NEED_DATA).unwrap();
    let recycled = io_buffers::read(region.as_slice(), 8).unwrap();
    assert!(recycled.needs_data());
    assert_eq!(recycled.buffer_id, 3);

    assert!(io_buffers::publish(region.as_mut_slice(), 12, 3).is_err());
}
