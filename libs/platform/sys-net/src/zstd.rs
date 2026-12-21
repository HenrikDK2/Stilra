//! Zstandard compression through the system `libzstd`, loaded on first use.
//!
//! The library is optional: callers fall back to storing data uncompressed when it is missing.
use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

type Ptr = *mut c_void;
type Bound = unsafe extern "C" fn(usize) -> usize;
type Compress = unsafe extern "C" fn(Ptr, usize, *const c_void, usize, i32) -> usize;
type Decompress = unsafe extern "C" fn(Ptr, usize, *const c_void, usize) -> usize;
type IsError = unsafe extern "C" fn(usize) -> u32;
type ContentSize = unsafe extern "C" fn(*const c_void, usize) -> u64;

/// `RTLD_NOW` from `<dlfcn.h>`.
const RTLD_NOW: i32 = 2;
/// `ZSTD_CONTENTSIZE_UNKNOWN` and `ZSTD_CONTENTSIZE_ERROR` are the two largest values.
const CONTENT_ERROR: u64 = u64::MAX - 1;

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> Ptr;
    fn dlsym(lib: Ptr, name: *const c_char) -> Ptr;
}

struct Library {
    bound: Bound,
    compress: Compress,
    decompress: Decompress,
    is_error: IsError,
    content_size: ContentSize,
}

fn symbol(lib: Ptr, name: &CStr) -> Option<Ptr> {
    // SAFETY: live library handle and NUL-terminated symbol name.
    let ptr = unsafe { dlsym(lib, name.as_ptr()) };
    (!ptr.is_null()).then_some(ptr)
}

fn load() -> Option<Library> {
    // SAFETY: NUL-terminated name; the handle is kept for the process lifetime.
    let mut lib = unsafe { dlopen(c"libzstd.so.1".as_ptr(), RTLD_NOW) };

    // The NixOS capability wrapper strips LD_LIBRARY_PATH; the package records the path.
    if lib.is_null()
        && let Some(path) = option_env!("STILRA_ZSTD_LIBRARY")
        && let Ok(path) = std::ffi::CString::new(path)
    {
        // SAFETY: as above.
        lib = unsafe { dlopen(path.as_ptr(), RTLD_NOW) };
    }

    if lib.is_null() {
        return None;
    }

    // SAFETY: each symbol is the documented libzstd function of exactly this signature.
    unsafe {
        Some(Library {
            bound: std::mem::transmute::<Ptr, Bound>(symbol(lib, c"ZSTD_compressBound")?),
            compress: std::mem::transmute::<Ptr, Compress>(symbol(lib, c"ZSTD_compress")?),
            decompress: std::mem::transmute::<Ptr, Decompress>(symbol(lib, c"ZSTD_decompress")?),
            is_error: std::mem::transmute::<Ptr, IsError>(symbol(lib, c"ZSTD_isError")?),
            content_size: std::mem::transmute::<Ptr, ContentSize>(symbol(
                lib,
                c"ZSTD_getFrameContentSize",
            )?),
        })
    }
}

fn library() -> Option<&'static Library> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    LIBRARY.get_or_init(load).as_ref()
}

/// Whether `libzstd` could be loaded.
///
/// ```
/// let _ = stilra_sys_net::zstd::available();
/// ```
pub fn available() -> bool {
    library().is_some()
}

/// Compress `data` into one frame; `None` when the library is missing or fails.
///
/// ```
/// if let Some(packed) = stilra_sys_net::zstd::compress(&[7; 4096], 3) {
///     assert_eq!(stilra_sys_net::zstd::decompress(&packed), Some(vec![7; 4096]));
/// }
/// ```
pub fn compress(data: &[u8], level: i32) -> Option<Vec<u8>> {
    let lib = library()?;
    // SAFETY: pure function of its argument.
    let mut out = vec![0; unsafe { (lib.bound)(data.len()) }];
    // SAFETY: `out` has the bound capacity; `data` is valid for its length.
    let size = unsafe {
        (lib.compress)(
            out.as_mut_ptr().cast(),
            out.len(),
            data.as_ptr().cast(),
            data.len(),
            level,
        )
    };

    // SAFETY: `size` came from the same library.
    if unsafe { (lib.is_error)(size) } != 0 {
        return None;
    }

    out.truncate(size);

    Some(out)
}

/// Largest single-frame output `decompress` will allocate upfront.
const MAX_DECOMPRESSED_BYTES: u64 = 256 << 20;
/// Decoded size always allowed before checking compressed-to-raw expansion ratio.
const FREE_DECOMPRESSED_BYTES: u64 = 1 << 20;
const MAX_EXPANSION: u64 = 1024;

/// Decompress one frame whose header records its size.
pub fn decompress(data: &[u8]) -> Option<Vec<u8>> {
    let lib = library()?;
    // SAFETY: `data` is valid for its length.
    let size = unsafe { (lib.content_size)(data.as_ptr().cast(), data.len()) };

    if size >= CONTENT_ERROR
        || size > MAX_DECOMPRESSED_BYTES
        || (size > FREE_DECOMPRESSED_BYTES && size / MAX_EXPANSION > data.len() as u64)
    {
        return None;
    }

    let mut out = vec![0; usize::try_from(size).ok()?];
    // SAFETY: `out` holds exactly the recorded content size.
    let written = unsafe {
        (lib.decompress)(
            out.as_mut_ptr().cast(),
            out.len(),
            data.as_ptr().cast(),
            data.len(),
        )
    };

    // SAFETY: `written` came from the same library.
    (unsafe { (lib.is_error)(written) } == 0 && written == out.len()).then_some(out)
}
