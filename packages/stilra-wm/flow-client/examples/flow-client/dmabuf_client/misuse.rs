//! Import requests that break the protocol.
use super::*;

/// Break the protocol the way `mode` asks and return the error code it must cause; `None` for a
/// mode that shows a buffer.
pub(super) fn provoke(
    mode: &str,
    params: &params::ZwpLinuxBufferParamsV1,
    fd: BorrowedFd<'_>,
    handle: &QueueHandle<Client>,
) -> Result<Option<u32>> {
    let add = |idx, offset, stride, modifier| params.add(fd, idx, offset, stride, 0, modifier);
    let flags = params::Flags::empty();

    Ok(Some(match mode {
        "dma-index" => {
            add(4, 0, STRIDE, 0);
            1
        }
        "dma-repeat" => {
            add(0, 0, STRIDE, 0);
            add(0, 0, STRIDE, 0);
            2
        }
        "dma-mod" => {
            add(0, 0, STRIDE, 1);
            4
        }
        "dma-empty" => {
            params.create(1, 1, XR24, flags);
            3
        }
        "dma-extra" => {
            add(0, 0, STRIDE, 0);
            add(1, 0, STRIDE, 0);
            params.create(1, 1, XR24, flags);
            3
        }
        "dma-used" => {
            add(0, 0, STRIDE, 0);
            params.create(1, 1, XR24, flags);
            add(0, 0, STRIDE, 0);
            0
        }
        "dma-format" => {
            add(0, 0, STRIDE, 0);
            params.create(1, 1, 0, flags);
            4
        }
        "dma-size" => {
            add(0, 0, STRIDE, 0);
            params.create_immed(0, 1, XR24, flags, handle, ());
            5
        }
        "dma-offset" => {
            add(0, u32::MAX, STRIDE, 0);
            params.create(1, 1, XR24, flags);
            6
        }
        "dma-stride" => {
            add(0, 0, 3, 0);
            params.create(1, 1, XR24, flags);
            6
        }
        "dma-flags" => {
            add(0, 0, STRIDE, 0);
            params.create(1, 1, XR24, params::Flags::from_bits_retain(8));
            4
        }
        "dma-pixels"
        | "dma-fence"
        | "dma-disconnect"
        | "dma-fullscreen"
        | "dma-fullscreen-fence" => return Ok(None),
        _ => return Err("unknown dma test".into()),
    }))
}
