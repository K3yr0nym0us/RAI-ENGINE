//! Embeds assets/RAI-ENGINE.ico as the Windows exe icon resource.

#[cfg(windows)]
fn main() {
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/RAI-ENGINE.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let mut res = winresource::WindowsResource::new();
    res.set_icon(icon.to_str().expect("icon path must be UTF-8"));
    res.compile()
        .expect("failed to compile Windows icon resource");
}

#[cfg(not(windows))]
fn main() {}
