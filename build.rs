// Embeds the icon and version info into monet.exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/monet.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/monet.ico");
        res.set("ProductName", "Monet");
        res.set("FileDescription", "Monet - Material You shell for Windows");
        res.set("CompanyName", "Monet");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the icon: {e}");
        }
    }
}
