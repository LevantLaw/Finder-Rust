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
    "archive",
    "disk-image",
    "font",
    "executable",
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
    match ext {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tiff" | "tif" | "heic" | "heif"
        | "svg" | "ico" | "icns" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "image" => {
            "image"
        }
        "mp4" | "mov" | "m4v" | "mkv" | "avi" | "webm" | "flv" | "wmv" | "mpg" | "mpeg" => "video",
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "opus" | "aiff" | "wma" => "audio",
        "pdf" => "pdf",
        "doc" | "docx" | "rtf" | "odt" | "pages" => "doc",
        "xls" | "xlsx" | "csv" | "numbers" | "ods" => "sheet",
        "ppt" | "pptx" | "key" | "odp" => "slide",
        "txt" | "log" | "conf" | "cfg" | "ini" | "toml" | "yaml" | "yml" | "xml" | "plist" => {
            "text"
        }
        "md" | "markdown" | "mdx" => "markdown",
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "rb" | "go" | "java" | "kt"
        | "swift" | "c" | "h" | "cpp" | "hpp" | "cc" | "cs" | "mm" | "html" | "htm" | "css"
        | "scss" | "less" | "json" | "sh" | "zsh" | "fish" | "sql" | "lua" | "php" | "vue"
        | "svelte" | "axaml" | "xaml" => "code",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "lz" | "lzma" | "lzw"
        | "arc" | "arj" | "ace" | "cab" | "tgz" => "archive",
        "dmg" | "iso" | "img" | "vhd" | "vmdk" => "disk-image",
        "ttf" | "otf" | "ttc" | "woff" | "woff2" => "font",
        "exe" | "app" | "command" | "bat" | "cmd" => "executable",
        _ => "generic",
    }
}
