// Embeds the application icon and the version resource (file version = Cargo version).
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/ytmusic.ico");
        res.set("ProductName", "YTMusic");
        res.set("FileDescription", "YTMusic");
        res.set("CompanyName", "Vexrion");
        res.compile().expect("failed to embed Windows resources");
    }
    println!("cargo:rerun-if-changed=assets/ytmusic.ico");
}
