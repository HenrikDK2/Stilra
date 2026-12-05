#![forbid(unsafe_code)]

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = stilra_os::xdg::pictures_dir()
        .ok_or("no pictures directory")?
        .join("Screenshots");
    stilra_app::screenshot::run(folder, std::env::args().skip(1))
}
