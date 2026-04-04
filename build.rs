use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    if !cfg!(target_os = "windows") {
        return Ok(());
    }

    let mut res = winres::WindowsResource::new();
    res.set_icon("assets/icon/fast-view.ico");
    if let Some(version) = option_env!("CARGO_PKG_VERSION") {
        res.set("FileVersion", version);
        res.set("ProductVersion", version);
    }
    println!("cargo:rerun-if-changed=assets/icon/fast-view.ico");
    res.compile()?;
    Ok(())
}
