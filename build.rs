fn main() {
    println!("cargo:rerun-if-changed=screen-tools.ico");
    println!("cargo:rerun-if-changed=assets/app-icon.png");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon_with_id("screen-tools.ico", "1")
            .set("ProductName", "Shutterpane")
            .set(
                "FileDescription",
                "Shutterpane screen capture and recording",
            );
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
            resource.set_windres_path("windres");
            resource.set_ar_path("ar");
        }
        if let Err(error) = resource.compile() {
            panic!("failed to compile Windows icon resource: {error}");
        }
    }
}
