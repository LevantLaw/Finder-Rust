//! 文件名到文件类型键的映射。
//!
//! 返回的 key 与前端类型卡片表共用，必须和 `KNOWN_KEYS` 保持一致；未知类型返回 `"generic"`。

/// 已知的文件类型键。前端 `components/icon/` 按这些 key 提供卡片外观。
pub const KNOWN_KEYS: &[&str] = &[
    "image",
    "video",
    "audio",
    "pdf",
    "doc",
    "sheet",
    "slide",
    "text",
    "markdown",
    "code",
    "code-cs",
    "code-js",
    "code-ts",
    "code-py",
    "code-java",
    "code-cpp",
    "code-rs",
    "code-json",
    "code-html",
    "code-css",
    "code-sql",
    "code-go",
    "code-swift",
    "code-kotlin",
    "code-ruby",
    "code-php",
    "code-lua",
    "code-c",
    "archive",
    "disk-image",
    "font",
    "executable",
    "apk",
    "exe",
    "msi",
    "dmg",
    "pkg",
    "ipa",
    "deb",
    "rpm",
    "package",
    "script",
    "generic",
];

/// 把完整文件名映射成稳定的类型键。
pub fn file_type_key(file_name: &str) -> &'static str {
    let lower = file_name.to_lowercase();
    if let Some(key) = special_file_key(&lower) {
        return key;
    }
    let ext = match lower.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext,
        _ => return "generic",
    };
    extension_key(ext)
}

/// 特殊文件名与复合扩展名。命中返回 `Some(key)`，否则走普通扩展名表。
pub fn special_file_key(lower_name: &str) -> Option<&'static str> {
    const COMPOUND_ARCHIVES: &[&str] = &[
        ".tar.gz",
        ".tar.bz2",
        ".tar.xz",
        ".tar.zst",
        ".tar.lz",
        ".tar.lzma",
        ".tar.lzw",
    ];
    if COMPOUND_ARCHIVES
        .iter()
        .any(|suffix| lower_name.ends_with(suffix))
    {
        return Some("archive");
    }
    match lower_name {
        "makefile" | "gnumakefile" | "dockerfile" | "containerfile" | "cmakelists.txt"
        | "justfile" => Some("code"),
        ".ds_store" | ".gitignore" | ".gitattributes" | ".gitmodules" | ".editorconfig"
        | ".env" => Some("text"),
        _ => None,
    }
}

fn extension_key(ext: &str) -> &'static str {
    // 图片扩展名与缩略图生成共用 `contracts` 里的同一张表，避免两处漏掉新格式。
    if contracts::is_image_extension(ext) {
        return "image";
    }
    match ext {
        "mp4" | "mov" | "m4v" | "mkv" | "avi" | "webm" | "flv" | "wmv" | "mpg" | "mpeg" => "video",
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "opus" | "aiff" | "wma" => "audio",
        "pdf" => "pdf",
        "doc" | "docx" | "rtf" | "odt" | "pages" => "doc",
        "xls" | "xlsx" | "csv" | "tsv" | "numbers" | "ods" => "sheet",
        "ppt" | "pptx" | "key" | "odp" => "slide",
        "txt" | "log" | "conf" | "cfg" | "ini" | "toml" | "yaml" | "yml" | "xml" | "plist" => {
            "text"
        }
        "md" | "markdown" | "mdx" => "markdown",
        "cs" => "code-cs",
        "js" | "jsx" | "mjs" | "cjs" => "code-js",
        "ts" | "tsx" => "code-ts",
        "py" => "code-py",
        "java" => "code-java",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "code-cpp",
        "rs" => "code-rs",
        "json" | "jsonc" | "json5" | "jsonl" | "ndjson" | "geojson" => "code-json",
        "html" | "htm" => "code-html",
        "css" | "scss" | "less" | "sass" => "code-css",
        "sql" => "code-sql",
        "go" => "code-go",
        "swift" => "code-swift",
        "kt" | "kts" => "code-kotlin",
        "rb" => "code-ruby",
        "php" => "code-php",
        "lua" => "code-lua",
        "c" | "h" | "mm" => "code-c",
        "vue" | "svelte" | "axaml" | "xaml" => "code",
        "sh" | "bash" | "zsh" | "fish" | "bat" | "cmd" | "ps1" | "psm1" => "script",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "lz" | "lzma" | "lzw"
        | "arc" | "arj" | "ace" | "cab" | "tgz" => "archive",
        "dmg" => "dmg",
        "iso" | "img" | "vhd" | "vmdk" => "disk-image",
        "ttf" | "otf" | "ttc" | "woff" | "woff2" => "font",
        "exe" => "exe",
        "apk" | "xapk" | "apks" | "aab" => "apk",
        "msi" | "msix" | "appx" => "msi",
        "pkg" | "mpkg" => "pkg",
        "ipa" => "ipa",
        "deb" => "deb",
        "rpm" => "rpm",
        "appimage" | "run" | "snap" => "package",
        "app" | "command" => "executable",
        _ => "generic",
    }
}
