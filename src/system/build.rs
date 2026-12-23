fn main() {
    println!("cargo:rerun-if-changed=native/sandbox.mm");
    println!("cargo:rerun-if-changed=native/vision.mm");
    println!("cargo:rerun-if-changed=native/disk.mm");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    cc::Build::new()
        .cpp(true)
        .file("native/sandbox.mm")
        .file("native/vision.mm")
        .file("native/disk.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("finder_rust_system_native");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=Foundation");
    println!("cargo:rustc-link-lib=framework=Vision");
}
