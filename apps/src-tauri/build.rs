fn main() {
    #[cfg(target_os = "macos")]
    {
        cc::Build::new()
            .cpp(true)
            .file("native/file_drag.mm")
            .file("native/settings_native.mm")
            .flag("-fobjc-arc")
            .flag("-std=c++17")
            .compile("finder_rust_native");
        println!("cargo:rerun-if-changed=native/file_drag.mm");
        println!("cargo:rerun-if-changed=native/settings_native.mm");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=CoreServices");
    }
    tauri_build::build()
}
