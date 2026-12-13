fn main() {
    slint_build::compile("ui/app.slint").expect("failed to compile Slint UI");

    #[cfg(target_os = "windows")]
    embed_windows_resources();
}

#[cfg(target_os = "windows")]
fn embed_windows_resources() {
    let icon_path = "../../assets/icons/poqol.ico";
    println!("cargo:rerun-if-changed={icon_path}");

    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id(icon_path, "1");
    res.set("ProductName", "Path of Quality of Life (PoQoL)");
    res.set("FileDescription", "Path of Exile 2 Native Overlay");
    res.set("LegalCopyright", "GPL-3.0-or-later");
    res.compile()
        .expect("failed to compile Windows icon and version resources");
}
