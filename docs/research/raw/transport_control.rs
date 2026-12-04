// Fixed-message AF_UNIX timing control, no registry, object map, fd passing or dispatch.
use std::{io::{self, Read, Write}, os::unix::net::UnixListener, path::PathBuf};
fn main() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap());
    assert!(dir.starts_with("/tmp"));
    let listener = UnixListener::bind(dir.join("control"))?;
    let (mut client, _) = listener.accept()?;
    let response: Vec<u8> = [6u32,12<<16,0,1,(12<<16)|1,6].into_iter()
        .flat_map(u32::to_ne_bytes).collect();
    let mut request = [0;12];
    while client.read_exact(&mut request).is_ok() { client.write_all(&response)?; }
    Ok(())
}
