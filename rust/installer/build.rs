// Embeds the setup icon and the version resource.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let icon = manifest.join("../../ytmusic.ico");
        let icon = icon.canonicalize().unwrap_or(icon);
        let mut res = winres::WindowsResource::new();
        res.set_icon(icon.to_string_lossy().as_ref());
        res.set("ProductName", "YTMusic Setup");
        res.set("FileDescription", "YTMusic Setup");
        res.set("CompanyName", "Vexrion");
        res.compile().expect("failed to embed Windows resources");
    }
    println!("cargo:rerun-if-changed=../../ytmusic.ico");
}
