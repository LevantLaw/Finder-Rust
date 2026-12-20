fn main() {
    println!("cargo:rerun-if-changed=native/settings_native.mm");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    cc::Build::new()
        .cpp(true)
        .file("native/settings_native.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("finder_rust_settings_native");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=CoreServices");
}
