//! 扫描 `assets/icons/*.svg`，生成按名称查 SVG 原文的静态表，供 `icons.rs` 编译期嵌入。

use std::env;
use std::fs;
use std::path::Path;

fn main() {
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let dir = Path::new(&manifest).join("assets/icons");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut icons: Vec<(String, String)> = fs::read_dir(&dir)
        .expect("read assets/icons")
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("svg") {
                return None;
            }
            let name = path.file_stem()?.to_str()?.to_owned();
            println!("cargo:rerun-if-changed={}", path.display());
            Some((name, path.file_name()?.to_str()?.to_owned()))
        })
        .collect();
    icons.sort();
    let mut out =
        String::from("pub fn svg_for(name: &str) -> Option<&'static str> {\n    match name {\n");
    for (name, file) in icons {
        out.push_str(&format!(
            "        {name:?} => Some(include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/assets/icons/{file}\"))),\n"
        ));
    }
    out.push_str("        _ => None,\n    }\n}\n");
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR");
    fs::write(Path::new(&out_dir).join("icon_assets.rs"), out).expect("write icon_assets.rs");
}
