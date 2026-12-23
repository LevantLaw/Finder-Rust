//! 搜索语法解析、Unicode 折叠、拼音首字母与可见性过滤。
//!
//! 匹配键只用于搜索，不改变文件系统路径本身（NFC/NFD 文件名可能是不同目录项）。

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use contracts::SearchOptions;

/// 搜索查询：名称词（同时匹配内容）、路径词、扩展名过滤。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub name_terms: Vec<String>,
    pub path_terms: Vec<String>,
    pub extensions: Vec<String>,
}

impl SearchQuery {
    pub fn is_empty(&self) -> bool {
        self.name_terms.is_empty() && self.path_terms.is_empty() && self.extensions.is_empty()
    }

    /// 解析输入：支持 `ext:pdf,txt`、`path:foo`、引号短语与反斜杠转义；
    /// 未闭合的引号在用户输入过程中同样有效。
    pub fn parse(input: &str) -> Self {
        let mut names = Vec::new();
        let mut paths = Vec::new();
        let mut extensions = Vec::new();
        for token in tokenize(input) {
            let lower_prefix = token.get(..4).unwrap_or("").to_ascii_lowercase();
            if lower_prefix == "ext:" {
                for ext in token[4..].split(',') {
                    let ext = ext.trim().trim_start_matches('.');
                    if !ext.is_empty() {
                        push_unique(&mut extensions, fold(ext));
                    }
                }
            } else if token
                .get(..5)
                .is_some_and(|p| p.eq_ignore_ascii_case("path:"))
            {
                if token.len() > 5 {
                    push_unique(&mut paths, fold(&token[5..]));
                }
            } else if !token.is_empty() {
                push_unique(&mut names, fold(&token));
            }
        }
        Self {
            name_terms: names,
            path_terms: paths,
            extensions,
        }
    }

    /// 直接匹配（实时枚举 / 单元测试用）：所有名称词、路径词与扩展名都需满足。
    pub fn matches(
        &self,
        name: &str,
        parent_path: &str,
        extension: &str,
        initials: &str,
        use_pinyin: bool,
    ) -> bool {
        let name_key = fold(name);
        let parent_key = fold(parent_path);
        self.name_terms.iter().all(|term| {
            name_key.contains(term.as_str()) || (use_pinyin && initials.contains(term.as_str()))
        }) && self
            .path_terms
            .iter()
            .all(|term| parent_key.contains(term.as_str()))
            && (self.extensions.is_empty()
                || self
                    .extensions
                    .contains(&fold(extension.trim_start_matches('.'))))
    }
}

fn push_unique(list: &mut Vec<String>, value: String) {
    if !value.is_empty() && !list.contains(&value) {
        list.push(value);
    }
}

/// 词法切分：空白分隔，双引号内保留空白，`\"` 与 `\\` 转义。
pub fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && matches!(chars.peek(), Some('"') | Some('\\')) {
            current.push(chars.next().unwrap());
        } else if c == '"' {
            quoted = !quoted;
        } else if c.is_whitespace() && !quoted {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// 搜索键折叠：NFC 规范化后转大写。
pub fn fold(value: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        if let Some(normalized) = macos::normalize_nfc(value) {
            return normalized.to_uppercase();
        }
    }
    value.to_uppercase()
}

/// 拼音首字母：逐字取汉字首字母，非汉字原样保留，再折叠为大写。
/// 仅在 macOS 上通过 CoreFoundation `Han-Latin` 转写。
pub fn pinyin_initials(name: &str) -> String {
    if name.is_empty() || !contains_han(name) {
        return String::new();
    }
    let mut result = String::with_capacity(name.len());
    for ch in name.chars() {
        if is_han(ch) {
            result.push_str(&han_initial(ch));
        } else {
            result.push(ch);
        }
    }
    fold(&result)
}

fn contains_han(text: &str) -> bool {
    text.chars().any(is_han)
}

fn is_han(ch: char) -> bool {
    let value = ch as u32;
    (0x3400..=0x9FFF).contains(&value)
        || (0xF900..=0xFAFF).contains(&value)
        || (0x20000..=0x323AF).contains(&value)
}

fn han_initial(ch: char) -> String {
    static CACHE: OnceLock<Mutex<HashMap<char, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(value) = map.get(&ch) {
            return value.clone();
        }
    }
    let initial = transliterate_initial(ch);
    if let Ok(mut map) = cache.lock() {
        map.insert(ch, initial.clone());
    }
    initial
}

#[cfg(target_os = "macos")]
fn transliterate_initial(ch: char) -> String {
    let original = ch.to_string();
    let Some(latin) = macos::transliterate_han_latin(&original) else {
        return original;
    };
    let upper = latin.to_uppercase();
    upper
        .chars()
        .find(|c| c.is_ascii_uppercase())
        .map(|c| c.to_string())
        .unwrap_or(original)
}

#[cfg(not(target_os = "macos"))]
fn transliterate_initial(ch: char) -> String {
    ch.to_string()
}

/// 可见性过滤：系统文件、点文件、点文件夹、临时文件与用户 Library 排除。
pub fn is_visible(
    options: &SearchOptions,
    path: &str,
    name: &str,
    is_directory: bool,
    root: Option<&str>,
    library: Option<&str>,
) -> bool {
    const SYSTEM_NAMES: &[&str] = &[
        ".DS_Store",
        "Thumbs.db",
        "desktop.ini",
        ".Spotlight-V100",
        ".Trashes",
        ".fseventsd",
        ".localized",
    ];
    if name.to_ascii_lowercase().ends_with(".fkfinder-tmp") {
        return false;
    }
    if options.hide_system_files
        && SYSTEM_NAMES
            .iter()
            .any(|candidate| name.eq_ignore_ascii_case(candidate))
    {
        return false;
    }
    if name.starts_with('.')
        && (if is_directory {
            options.hide_dot_folders
        } else {
            options.hide_dot_files
        })
    {
        return false;
    }
    if options.hide_dot_folders {
        let path_ref = Path::new(path);
        let root_ref = root.map(Path::new);
        if has_hidden_folder_component(path_ref, root_ref, is_directory) {
            return false;
        }
    }
    if let Some(library_str) = library {
        if is_within(path, library_str) {
            let exclude = match root {
                Some(root) => {
                    let root = root.trim_end_matches('/');
                    root != library_str && is_within(library_str, root)
                }
                None => true,
            };
            if exclude {
                return false;
            }
        }
    }
    true
}

/// 预先算好用户 Library 路径，查询时每个候选不再重复读取 HOME 环境变量。
pub fn home_library() -> Option<String> {
    std::env::var_os("HOME").map(|home| {
        Path::new(&home)
            .join("Library")
            .to_string_lossy()
            .into_owned()
    })
}

fn has_hidden_folder_component(path: &Path, root: Option<&Path>, is_directory: bool) -> bool {
    let relative = match root {
        Some(root) => path.strip_prefix(root).unwrap_or(path),
        None => path,
    };
    let mut components = relative.components().peekable();
    while let Some(component) = components.next() {
        let text = component.as_os_str().to_string_lossy();
        if text.starts_with('.') {
            let is_last = components.peek().is_none();
            if !is_last || is_directory {
                return true;
            }
        }
    }
    false
}

fn is_within(path: &str, root: &str) -> bool {
    let root = root.trim_end_matches('/');
    if root.is_empty() {
        return path.starts_with('/');
    }
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_void};

    type CFStringRef = *const c_void;
    type CFMutableStringRef = *mut c_void;
    type CFAllocatorRef = *const c_void;
    type CFIndex = isize;
    type Boolean = u8;

    const UTF8: u32 = 0x0800_0100;
    const NORMALIZATION_FORM_C: isize = 2;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringCreateWithCString(
            alloc: CFAllocatorRef,
            c_str: *const c_char,
            encoding: u32,
        ) -> CFStringRef;
        fn CFStringCreateMutableCopy(
            alloc: CFAllocatorRef,
            max_length: CFIndex,
            source: CFStringRef,
        ) -> CFMutableStringRef;
        fn CFStringTransform(
            string: CFMutableStringRef,
            range: *mut c_void,
            transform: CFStringRef,
            reverse: Boolean,
        ) -> Boolean;
        fn CFStringNormalize(string: CFMutableStringRef, form: isize);
        fn CFStringGetLength(string: CFStringRef) -> CFIndex;
        fn CFStringGetMaximumSizeForEncoding(length: CFIndex, encoding: u32) -> CFIndex;
        fn CFStringGetCString(
            string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: CFIndex,
            encoding: u32,
        ) -> Boolean;
        fn CFRelease(value: *const c_void);
    }

    struct CfString(CFStringRef);

    impl CfString {
        fn from_str(value: &str) -> Option<Self> {
            let c_string = CString::new(value).ok()?;
            let ptr =
                unsafe { CFStringCreateWithCString(std::ptr::null(), c_string.as_ptr(), UTF8) };
            (!ptr.is_null()).then_some(Self(ptr))
        }

        fn mutable_copy(&self) -> Option<CFMutableStringRef> {
            let ptr = unsafe { CFStringCreateMutableCopy(std::ptr::null(), 0, self.0) };
            (!ptr.is_null()).then_some(ptr)
        }
    }

    impl Drop for CfString {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0) };
        }
    }

    fn read_utf8(string: CFStringRef) -> Option<String> {
        let length = unsafe { CFStringGetLength(string) };
        let capacity = unsafe { CFStringGetMaximumSizeForEncoding(length, UTF8) } + 1;
        if capacity <= 1 {
            return None;
        }
        let mut buffer = vec![0u8; capacity as usize];
        let ok = unsafe {
            CFStringGetCString(string, buffer.as_mut_ptr().cast::<c_char>(), capacity, UTF8)
        };
        if ok == 0 {
            return None;
        }
        let end = buffer.iter().position(|b| *b == 0).unwrap_or(buffer.len());
        Some(String::from_utf8_lossy(&buffer[..end]).into_owned())
    }

    pub fn normalize_nfc(value: &str) -> Option<String> {
        if value.is_ascii() {
            return Some(value.to_owned());
        }
        let source = CfString::from_str(value)?;
        let mutable = source.mutable_copy()?;
        unsafe {
            CFStringNormalize(mutable, NORMALIZATION_FORM_C);
        }
        let result = read_utf8(mutable);
        unsafe { CFRelease(mutable) };
        result
    }

    pub fn transliterate_han_latin(value: &str) -> Option<String> {
        let source = CfString::from_str(value)?;
        let transform = CfString::from_str("Han-Latin")?;
        let mutable = source.mutable_copy()?;
        let ok = unsafe { CFStringTransform(mutable, std::ptr::null_mut(), transform.0, 0) };
        let result = if ok != 0 { read_utf8(mutable) } else { None };
        unsafe { CFRelease(mutable) };
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ext_path_and_quoted_phrases() {
        let query = SearchQuery::parse(r#"report "my file" ext:.PDF,md path:Users/me"#);
        assert_eq!(query.name_terms, vec!["REPORT", "MY FILE"]);
        assert_eq!(query.path_terms, vec!["USERS/ME"]);
        assert_eq!(query.extensions, vec!["PDF", "MD"]);
    }

    #[test]
    fn unfinished_quote_is_valid() {
        let query = SearchQuery::parse("\"unfinished phrase");
        assert_eq!(query.name_terms, vec!["UNFINISHED PHRASE"]);
    }

    #[test]
    fn pinyin_initials_transliterate_han() {
        assert_eq!(pinyin_initials("合同2026.pdf"), "HT2026.PDF");
        assert_eq!(pinyin_initials("notes.txt"), "");
    }
}
