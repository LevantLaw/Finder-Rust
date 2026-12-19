//! 基于 macOS Launch Services 的应用候选、默认应用与图标查询。
//!
//! 通过 `/usr/bin/osascript -l JavaScript` 调用 AppKit 桥，返回值保持 JSON 字符串，
//! 调用方无需依赖平台原生库；失败时一律优雅降级为空结果。

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use serde_json::{Map, Value};

const SCRIPT: &str = r#"ObjC.import('AppKit');
ObjC.import('Foundation');
ObjC.import('CoreServices');
ObjC.bindFunction('UTTypeCreatePreferredIdentifierForTag', ['id', ['id', 'id', 'id']]);
ObjC.bindFunction('LSSetDefaultRoleHandlerForContentType', ['int', ['id', 'uint32', 'id']]);
var ICON_SIZE = 256;
function pngBase64(path, size) {
  try {
    var icon = $.NSWorkspace.sharedWorkspace.iconForFile(path);
    if (!icon || icon.isNil()) return null;
    var rep = $.NSBitmapImageRep.imageRepWithData(icon.TIFFRepresentation);
    if (!rep || rep.isNil()) return null;
    var cg = rep.CGImage;
    if (!cg) return null;
    var cs = $.CGColorSpaceCreateDeviceRGB();
    var ctx = $.CGBitmapContextCreate(null, size, size, 8, size * 4, cs, $.kCGImageAlphaPremultipliedLast);
    if (!ctx) return null;
    $.CGContextSetInterpolationQuality(ctx, $.kCGInterpolationHigh);
    $.CGContextDrawImage(ctx, $.CGRectMake(0, 0, size, size), cg);
    var outImg = $.CGBitmapContextCreateImage(ctx);
    var outRep = $.NSBitmapImageRep.alloc.initWithCGImage(outImg);
    var data = outRep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $());
    return data && !data.isNil() ? ObjC.unwrap(data.base64EncodedStringWithOptions(0)) : null;
  } catch (e) { return null; }
}
function infoForURL(url, withIcon) {
  try {
    var bundle = $.NSBundle.bundleWithURL(url);
    var id = bundle && !bundle.isNil() ? ObjC.unwrap(bundle.bundleIdentifier) : null;
    if (!id) return null;
    var path = ObjC.unwrap(url.path);
    var info = {
      name: ObjC.unwrap(url.URLByDeletingPathExtension.lastPathComponent),
      bundleId: id,
      path: path
    };
    if (withIcon) info.iconBase64 = pngBase64(path, ICON_SIZE);
    return info;
  } catch (e) { return null; }
}
function run(argv) {
  try {
    var mode = argv[0];
    var ws = $.NSWorkspace.sharedWorkspace;
    if (mode === 'apps' || mode === 'default') {
      var fileURL = $.NSURL.fileURLWithPath(argv[1]);
      if (mode === 'default') {
        var appURL = ws.URLForApplicationToOpenURL(fileURL);
        if (!appURL || appURL.isNil()) return '';
        var info = infoForURL(appURL, true);
        return info ? JSON.stringify(info) : '';
      }
      var ordered = [];
      var def = ws.URLForApplicationToOpenURL(fileURL);
      if (def && !def.isNil()) ordered.push(def);
      var urls = ws.URLsForApplicationsToOpenURL(fileURL);
      if (urls && !urls.isNil()) {
        var n = ObjC.unwrap(urls.count);
        for (var i = 0; i < n; i++) ordered.push(urls.objectAtIndex(i));
      }
      var out = [];
      var seen = {};
      for (var j = 0; j < ordered.length; j++) {
        var u = ordered[j];
        var bundle = $.NSBundle.bundleWithURL(u);
        var id = bundle && !bundle.isNil() ? ObjC.unwrap(bundle.bundleIdentifier) : null;
        if (!id || seen[id]) continue;
        seen[id] = true;
        var entry = infoForURL(u, false);
        if (entry) out.push(entry);
      }
      return JSON.stringify(out);
    }
    if (mode === 'apps-batch') {
      var out = [];
      for (var k = 1; k < argv.length; k++) {
        var fileURL = $.NSURL.fileURLWithPath(argv[k]);
        var ordered = [];
        var def = ws.URLForApplicationToOpenURL(fileURL);
        if (def && !def.isNil()) ordered.push(def);
        var urls = ws.URLsForApplicationsToOpenURL(fileURL);
        if (urls && !urls.isNil()) {
          var n = ObjC.unwrap(urls.count);
          for (var i = 0; i < n; i++) ordered.push(urls.objectAtIndex(i));
        }
        var list = [];
        var seen = {};
        for (var j = 0; j < ordered.length; j++) {
          var u = ordered[j];
          var bundle = $.NSBundle.bundleWithURL(u);
          var id = bundle && !bundle.isNil() ? ObjC.unwrap(bundle.bundleIdentifier) : null;
          if (!id || seen[id]) continue;
          seen[id] = true;
          var entry = infoForURL(u, false);
          if (entry) list.push(entry);
        }
        out.push(list);
      }
      return JSON.stringify(out);
    }
    if (mode === 'bundles') {
      var out = [];
      for (var i = 1; i < argv.length; i++) {
        var url = ws.URLForApplicationWithBundleIdentifier(argv[i]);
        out.push(url && !url.isNil() ? infoForURL(url, true) : null);
      }
      return JSON.stringify(out);
    }
    if (mode === 'icons') {
      var out = [];
      for (var i = 1; i < argv.length; i++) out.push(pngBase64(argv[i], ICON_SIZE));
      return JSON.stringify(out);
    }
    if (mode === 'app-path') {
      var appURL = ws.URLForApplicationWithBundleIdentifier(argv[1]);
      return appURL && !appURL.isNil() ? ObjC.unwrap(appURL.path) : '';
    }
    if (mode === 'set-default') {
      var ext = argv[1];
      var bundleId = argv[2];
      var appURL = ws.URLForApplicationWithBundleIdentifier(bundleId);
      if (!appURL || appURL.isNil()) return JSON.stringify({ ok: false });
      var uti = $.UTTypeCreatePreferredIdentifierForTag($('public.filename-extension'), $(ext), $());
      if (!uti) return JSON.stringify({ ok: false });
      var status = $.LSSetDefaultRoleHandlerForContentType(ObjC.unwrap(uti), 0xffffffff, bundleId);
      return JSON.stringify({ ok: status === 0, status: status });
    }
  } catch (e) {
    return '';
  }
  return '';
}"#;

fn run_script(args: &[&str]) -> Option<String> {
    let output = Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", SCRIPT])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!raw.is_empty()).then_some(raw)
}

fn apps_cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn bundles_cache() -> &'static Mutex<HashMap<String, Option<Value>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Value>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_get(key: &str) -> Option<String> {
    apps_cache()
        .lock()
        .ok()
        .and_then(|cache| cache.get(key).cloned())
}

const MAX_APPS_CACHE_ENTRIES: usize = 64;

fn cache_put(key: String, value: String) {
    if let Ok(mut cache) = apps_cache().lock() {
        if !cache.contains_key(&key) && cache.len() >= MAX_APPS_CACHE_ENTRIES {
            if let Some(oldest) = cache.keys().next().cloned() {
                cache.remove(&oldest);
            }
        }
        cache.insert(key, value);
    }
}

fn normalize_extension(extension: &str) -> Option<String> {
    let clean = extension
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    if clean.is_empty() || !clean.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        return None;
    }
    Some(clean)
}

fn probe_file(extension: &str) -> Option<PathBuf> {
    let ext = normalize_extension(extension)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "finder-rust-probe-{}-{stamp}.{ext}",
        std::process::id()
    ));
    std::fs::write(&path, b"").ok()?;
    Some(path)
}

fn with_probe<T>(extension: &str, work: impl FnOnce(&Path) -> T) -> Option<T> {
    let path = probe_file(extension)?;
    let result = work(&path);
    let _ = std::fs::remove_file(&path);
    Some(result)
}

fn parse_app_info_value(item: &Value) -> Option<Value> {
    let bundle_id = item.get("bundleId").and_then(Value::as_str)?;
    if bundle_id.is_empty() {
        return None;
    }
    let mut obj = Map::new();
    obj.insert("bundleId".into(), Value::String(bundle_id.to_owned()));
    obj.insert(
        "name".into(),
        Value::String(
            item.get("name")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .unwrap_or(bundle_id)
                .to_owned(),
        ),
    );
    obj.insert(
        "path".into(),
        Value::String(
            item.get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        ),
    );
    let icon = item
        .get("iconBase64")
        .and_then(Value::as_str)
        .filter(|icon| !icon.is_empty());
    obj.insert(
        "iconBase64".into(),
        icon.map(|icon| Value::String(icon.to_owned()))
            .unwrap_or(Value::Null),
    );
    Some(Value::Object(obj))
}

/// 解析 JXA 返回的应用数组：过滤无标识项并按 `bundleId` 去重。
pub fn parse_apps(raw: &str) -> Value {
    let parsed: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
    parse_apps_value(&parsed)
}

fn parse_apps_value(parsed: &Value) -> Value {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if let Value::Array(items) = parsed {
        for item in items {
            let Some(info) = parse_app_info_value(item) else {
                continue;
            };
            let Some(bundle_id) = info.get("bundleId").and_then(Value::as_str) else {
                continue;
            };
            if !seen.insert(bundle_id.to_owned()) {
                continue;
            }
            out.push(info);
        }
    }
    Value::Array(out)
}

fn cache_key_for_path(path: &str) -> String {
    let path_ref = Path::new(path);
    if path_ref.is_dir() {
        return format!("path:{path}");
    }
    match path_ref.extension().and_then(|ext| ext.to_str()) {
        Some(ext) if !ext.is_empty() => format!("ext:{}", ext.to_ascii_lowercase()),
        _ => format!("path:{path}"),
    }
}

/// 查询系统上能打开该路径的应用（默认应用排在首位），返回 JSON 数组。
pub fn applications_for_path(path: &str) -> String {
    let key = cache_key_for_path(path);
    if let Some(cached) = cache_get(&key) {
        return cached;
    }
    let raw = run_script(&["apps", path]).unwrap_or_default();
    let mut parsed = parse_apps(&raw);
    fill_app_icons(&mut parsed);
    let json = parsed.to_string();
    cache_put(key, json.clone());
    json
}

/// 按扩展名查询系统上能打开该类型文件的应用（默认应用排在首位），返回 JSON 数组。
pub fn applications_for_extension(extension: &str) -> String {
    let Some(ext) = normalize_extension(extension) else {
        return "[]".to_string();
    };
    let key = format!("ext:{ext}");
    if let Some(cached) = cache_get(&key) {
        return cached;
    }
    let raw = with_probe(&ext, |probe| {
        let probe = probe.to_string_lossy();
        run_script(&["apps", probe.as_ref()]).unwrap_or_default()
    })
    .unwrap_or_default();
    let mut parsed = parse_apps(&raw);
    fill_app_icons(&mut parsed);
    let json = parsed.to_string();
    cache_put(key, json.clone());
    json
}

/// 一次调用查询多个扩展名的候选应用，返回与输入顺序一致的 JSON 数组的数组。
///
/// 所有扩展名共用一个 JXA 进程，图标统一经 [`icons_for_paths`] 缓存与并行生成。
pub fn applications_for_extensions(extensions: &[String]) -> String {
    let normalized: Vec<Option<String>> = extensions
        .iter()
        .map(|extension| normalize_extension(extension))
        .collect();
    let mut missing: Vec<String> = Vec::new();
    let mut seen_missing = HashSet::new();
    for ext in normalized.iter().flatten() {
        if seen_missing.insert(ext.clone()) && cache_get(&format!("ext:{ext}")).is_none() {
            missing.push(ext.clone());
        }
    }
    let mut probes: Vec<(String, PathBuf)> = Vec::new();
    for ext in &missing {
        if let Some(path) = probe_file(ext) {
            probes.push((ext.clone(), path));
        }
    }
    let mut resolved: HashMap<String, Value> = HashMap::new();
    if !probes.is_empty() {
        let probe_strings: Vec<String> = probes
            .iter()
            .map(|(_, path)| path.to_string_lossy().into_owned())
            .collect();
        let mut args: Vec<&str> = Vec::with_capacity(probe_strings.len() + 1);
        args.push("apps-batch");
        args.extend(probe_strings.iter().map(String::as_str));
        let raw = run_script(&args);
        for (_, probe) in &probes {
            let _ = std::fs::remove_file(probe);
        }
        let parsed: Value = raw
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or(Value::Null);
        let arrays = match parsed {
            Value::Array(items) => items,
            _ => Vec::new(),
        };
        let mut lists: Vec<(String, Value)> = Vec::new();
        let mut all_paths: Vec<String> = Vec::new();
        let mut seen_paths = HashSet::new();
        for (index, (ext, _)) in probes.iter().enumerate() {
            let list = arrays
                .get(index)
                .map(parse_apps_value)
                .unwrap_or_else(|| Value::Array(Vec::new()));
            collect_missing_icon_paths(&list, &mut all_paths, &mut seen_paths);
            lists.push((ext.clone(), list));
        }
        if !all_paths.is_empty() {
            let icons = icons_for_paths(&all_paths);
            let map: HashMap<String, Option<String>> = all_paths.into_iter().zip(icons).collect();
            for (_, list) in lists.iter_mut() {
                apply_icon_map(list, &map);
            }
        }
        for (ext, list) in lists {
            let json = list.to_string();
            cache_put(format!("ext:{ext}"), json);
            resolved.insert(ext, list);
        }
    }
    let out: Vec<Value> = normalized
        .iter()
        .map(|ext| {
            let Some(ext) = ext else {
                return Value::Array(Vec::new());
            };
            if let Some(value) = resolved.get(ext) {
                return value.clone();
            }
            cache_get(&format!("ext:{ext}"))
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                .unwrap_or_else(|| Value::Array(Vec::new()))
        })
        .collect();
    Value::Array(out).to_string()
}

/// 查询路径当前默认应用，返回 `{ bundleId, name, path, iconBase64 }` 的 JSON。
pub fn default_application(path: &str) -> Option<String> {
    let raw = run_script(&["default", path])?;
    let parsed: Value = serde_json::from_str(&raw).ok()?;
    parse_app_info_value(&parsed).map(|info| info.to_string())
}

/// 为扩展名设置系统默认应用；成功后清掉对应候选缓存。
pub fn set_default_application_for_extension(extension: &str, bundle_id: &str) -> bool {
    let Some(ext) = normalize_extension(extension) else {
        return false;
    };
    let bundle_id = bundle_id.trim();
    if bundle_id.is_empty() || bundle_id.starts_with('-') {
        return false;
    }
    let raw = run_script(&["set-default", &ext, bundle_id]).unwrap_or_default();
    let ok = serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|value| value.get("ok").and_then(Value::as_bool))
        .unwrap_or(false);
    if ok {
        if let Ok(mut cache) = apps_cache().lock() {
            cache.remove(&format!("ext:{ext}"));
        }
    }
    ok
}

/// 批量按 `bundleId` 查询应用信息与图标，返回 `bundleId -> info`。
pub fn bundle_infos(bundle_ids: &[String]) -> HashMap<String, Value> {
    let mut result = HashMap::new();
    let mut missing = Vec::new();
    let mut seen = HashSet::new();
    if let Ok(cache) = bundles_cache().lock() {
        for id in bundle_ids {
            if !seen.insert(id.clone()) {
                continue;
            }
            match cache.get(id) {
                Some(Some(info)) => {
                    result.insert(id.clone(), info.clone());
                }
                Some(None) => {}
                None => missing.push(id.clone()),
            }
        }
    }
    if !missing.is_empty() {
        let mut args: Vec<&str> = vec!["bundles"];
        args.extend(missing.iter().map(String::as_str));
        let parsed = run_script(&args).and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
        let items = match parsed {
            Some(Value::Array(items)) => items,
            _ => Vec::new(),
        };
        let mut cache_updates = Vec::new();
        for (index, id) in missing.iter().enumerate() {
            let info = items.get(index).and_then(parse_app_info_value);
            if let Some(info) = &info {
                result.insert(id.clone(), info.clone());
            }
            cache_updates.push((id.clone(), info));
        }
        if let Ok(mut cache) = bundles_cache().lock() {
            for (id, info) in cache_updates {
                if !cache.contains_key(&id) && cache.len() >= MAX_APPS_CACHE_ENTRIES {
                    if let Some(oldest) = cache.keys().next().cloned() {
                        cache.remove(&oldest);
                    }
                }
                cache.insert(id, info);
            }
        }
    }
    result
}

/// 按 bundle id 查找系统中的应用包路径；找不到时返回 `None`。
pub fn application_path_for_bundle_id(bundle_id: &str) -> Option<String> {
    let bundle_id = bundle_id.trim();
    if bundle_id.is_empty() {
        return None;
    }
    let raw = run_script(&["app-path", bundle_id])?;
    let path = raw.trim();
    (!path.is_empty()).then(|| path.to_owned())
}

/// 读取某个 `.app` 路径的图标（256px PNG 的 base64）。
pub fn icon_for_path(path: &str) -> Option<String> {
    icons_for_paths(&[path.to_owned()])
        .into_iter()
        .next()
        .flatten()
}

/// 批量读取多个应用路径的图标；无法读取的项返回 `None`。
///
/// 结果按路径与修改时间缓存在内存中；未命中的项分块并行调用 JXA 生成，
/// 同一批里的重复路径只生成一次。
pub fn icons_for_paths(paths: &[String]) -> Vec<Option<String>> {
    icons_for_paths_impl(paths, fetch_icons_chunk)
}

const MAX_ICON_CACHE_ENTRIES: usize = 256;
const MAX_ICON_CACHE_CHARS: usize = 8 * 1024 * 1024;

struct CachedIcon {
    mtime: Option<SystemTime>,
    icon: Option<String>,
}

struct IconCache {
    entries: HashMap<String, CachedIcon>,
    order: VecDeque<String>,
    chars: usize,
}

impl IconCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            chars: 0,
        }
    }

    fn touch(&mut self, path: &str) {
        self.order.retain(|item| item != path);
        self.order.push_back(path.to_owned());
    }

    fn lookup(&mut self, path: &str, mtime: Option<SystemTime>) -> Option<Option<String>> {
        let icon = {
            let entry = self.entries.get(path)?;
            if entry.mtime != mtime {
                return None;
            }
            entry.icon.clone()
        };
        self.touch(path);
        Some(icon)
    }

    fn insert(&mut self, path: String, mtime: Option<SystemTime>, icon: Option<String>) {
        let weight = path.len() + icon.as_ref().map_or(0, String::len);
        if let Some(previous) = self.entries.remove(&path) {
            self.chars = self
                .chars
                .saturating_sub(path.len() + previous.icon.as_ref().map_or(0, String::len));
        }
        self.chars = self.chars.saturating_add(weight);
        self.entries
            .insert(path.clone(), CachedIcon { mtime, icon });
        self.touch(&path);
        while self.entries.len() > MAX_ICON_CACHE_ENTRIES || self.chars > MAX_ICON_CACHE_CHARS {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.chars = self
                    .chars
                    .saturating_sub(oldest.len() + removed.icon.as_ref().map_or(0, String::len));
            }
        }
    }
}

fn icon_cache() -> &'static Mutex<IconCache> {
    static CACHE: OnceLock<Mutex<IconCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(IconCache::new()))
}

fn icon_fetch_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn path_mtime(path: &str) -> Option<SystemTime> {
    std::fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
}

fn fetch_icons_chunk(chunk: &[String]) -> Vec<Option<String>> {
    if chunk.is_empty() {
        return Vec::new();
    }
    let mut args: Vec<&str> = Vec::with_capacity(chunk.len() + 1);
    args.push("icons");
    args.extend(chunk.iter().map(String::as_str));
    let Some(raw) = run_script(&args) else {
        return vec![None; chunk.len()];
    };
    let parsed: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    let Some(items) = parsed.as_array() else {
        return vec![None; chunk.len()];
    };
    (0..chunk.len())
        .map(|index| {
            items
                .get(index)
                .and_then(Value::as_str)
                .filter(|icon| !icon.is_empty())
                .map(str::to_owned)
        })
        .collect()
}

fn icons_for_paths_impl<F>(paths: &[String], fetch: F) -> Vec<Option<String>>
where
    F: Fn(&[String]) -> Vec<Option<String>> + Sync,
{
    if paths.is_empty() {
        return Vec::new();
    }
    // 串行化未命中的抓取，避免多个并发调用重复生成同一批图标。
    let _guard = icon_fetch_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut result = vec![None; paths.len()];
    let mut miss_indices: HashMap<String, Vec<usize>> = HashMap::new();
    {
        let mut cache = icon_cache().lock().unwrap_or_else(|e| e.into_inner());
        for (index, path) in paths.iter().enumerate() {
            let mtime = path_mtime(path);
            if let Some(icon) = cache.lookup(path, mtime) {
                result[index] = icon;
                continue;
            }
            miss_indices.entry(path.clone()).or_default().push(index);
        }
    }
    if miss_indices.is_empty() {
        return result;
    }
    let unique: Vec<String> = miss_indices.keys().cloned().collect();
    const CHUNK_SIZE: usize = 24;
    let fetched: Vec<(String, Option<String>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = unique
            .chunks(CHUNK_SIZE)
            .map(|chunk| {
                let fetch = &fetch;
                scope.spawn(move || {
                    let icons = fetch(chunk);
                    chunk
                        .iter()
                        .enumerate()
                        .map(|(offset, path)| (path.clone(), icons.get(offset).cloned().flatten()))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap_or_default())
            .collect()
    });
    {
        let mut cache = icon_cache().lock().unwrap_or_else(|e| e.into_inner());
        for (path, icon) in &fetched {
            cache.insert(path.clone(), path_mtime(path), icon.clone());
        }
    }
    for (path, icon) in fetched {
        if let Some(indices) = miss_indices.remove(&path) {
            for index in indices {
                result[index] = icon.clone();
            }
        }
    }
    result
}

fn collect_missing_icon_paths(value: &Value, out: &mut Vec<String>, seen: &mut HashSet<String>) {
    let Value::Array(items) = value else {
        return;
    };
    for item in items {
        let Some(path) = item.get("path").and_then(Value::as_str) else {
            continue;
        };
        if path.is_empty() {
            continue;
        }
        let has_icon = item
            .get("iconBase64")
            .and_then(Value::as_str)
            .is_some_and(|icon| !icon.is_empty());
        if !has_icon && seen.insert(path.to_owned()) {
            out.push(path.to_owned());
        }
    }
}

fn apply_icon_map(value: &mut Value, icons: &HashMap<String, Option<String>>) {
    let Value::Array(items) = value else {
        return;
    };
    for item in items.iter_mut() {
        let Some(obj) = item.as_object_mut() else {
            continue;
        };
        let has_icon = obj
            .get("iconBase64")
            .and_then(Value::as_str)
            .is_some_and(|icon| !icon.is_empty());
        if has_icon {
            continue;
        }
        let icon = obj
            .get("path")
            .and_then(Value::as_str)
            .and_then(|path| icons.get(path))
            .cloned()
            .flatten();
        obj.insert(
            "iconBase64".into(),
            icon.map(Value::String).unwrap_or(Value::Null),
        );
    }
}

fn fill_app_icons(value: &mut Value) {
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    collect_missing_icon_paths(value, &mut paths, &mut seen);
    if paths.is_empty() {
        return;
    }
    let icons = icons_for_paths(&paths);
    let map: HashMap<String, Option<String>> = paths.into_iter().zip(icons).collect();
    apply_icon_map(value, &map);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_rejects_invalid_extensions() {
        assert_eq!(normalize_extension(" .TXT "), Some("txt".into()));
        assert_eq!(normalize_extension("md"), Some("md".into()));
        assert_eq!(normalize_extension(".tar.gz"), None);
        assert_eq!(normalize_extension(""), None);
        assert_eq!(normalize_extension("../txt"), None);
    }

    #[test]
    fn parses_apps_filters_missing_and_dedupes() {
        let raw = r#"[
            {"name":"TextEdit","bundleId":"com.apple.TextEdit","path":"/A.app","iconBase64":"abc"},
            {"name":"Dup","bundleId":"com.apple.TextEdit","path":"/B.app","iconBase64":null},
            {"name":"NoId","path":"/C.app"},
            {"bundleId":"com.example.plain","path":"/D.app"}
        ]"#;
        let parsed = parse_apps(raw);
        let apps = parsed.as_array().unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0]["bundleId"], "com.apple.TextEdit");
        assert_eq!(apps[0]["iconBase64"], "abc");
        assert_eq!(apps[1]["name"], "com.example.plain");
        assert!(apps[1]["iconBase64"].is_null());
    }

    #[test]
    fn parse_apps_handles_invalid_payload() {
        assert_eq!(parse_apps("not json"), Value::Array(vec![]));
    }

    #[test]
    fn rejects_invalid_extension_for_default_app() {
        assert!(!set_default_application_for_extension(
            "../txt",
            "com.apple.TextEdit"
        ));
    }

    #[test]
    fn batch_extensions_returns_empty_lists_for_invalid_input() {
        let out = applications_for_extensions(&["../txt".into(), "".into()]);
        assert_eq!(out, "[[],[]]");
    }

    #[test]
    fn icon_cache_evicts_beyond_limits() {
        let mut cache = IconCache::new();
        for index in 0..MAX_ICON_CACHE_ENTRIES + 5 {
            cache.insert(format!("/tmp/icon-{index}.app"), None, Some("x".repeat(64)));
        }
        assert_eq!(cache.entries.len(), MAX_ICON_CACHE_ENTRIES);
        assert!(cache.chars <= MAX_ICON_CACHE_CHARS);
    }

    #[test]
    fn icon_cache_dedupes_and_invalidates_on_mtime_change() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let dir = std::env::temp_dir().join(format!(
            "finder-rust-icon-cache-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Demo.app");
        std::fs::write(&path, b"a").unwrap();
        let path = path.to_string_lossy().into_owned();
        let calls = AtomicUsize::new(0);
        let fetch = |chunk: &[String]| {
            calls.fetch_add(1, Ordering::SeqCst);
            chunk
                .iter()
                .map(|item| Some(format!("icon:{item}")))
                .collect::<Vec<_>>()
        };

        let first = icons_for_paths_impl(std::slice::from_ref(&path), fetch);
        assert_eq!(first, vec![Some(format!("icon:{path}"))]);
        let second = icons_for_paths_impl(std::slice::from_ref(&path), fetch);
        assert_eq!(second, first);
        let duplicate = icons_for_paths_impl(&[path.clone(), path.clone()], fetch);
        assert_eq!(duplicate, vec![first[0].clone(), first[0].clone()]);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() + std::time::Duration::from_secs(5))
            .unwrap();
        drop(file);
        let refreshed = icons_for_paths_impl(std::slice::from_ref(&path), fetch);
        assert_eq!(refreshed, first);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 需要真实 macOS Launch Services 的冒烟自检：`FINDER_RUST_LS_SMOKE=1 cargo test -p settings`。
    #[test]
    fn launch_services_smoke_returns_candidates_and_icons() {
        if std::env::var_os("FINDER_RUST_LS_SMOKE").is_none() {
            return;
        }
        let apps: Value =
            serde_json::from_str(&applications_for_extension(".txt")).expect("apps json");
        let list = apps.as_array().expect("array");
        assert!(!list.is_empty(), "expected candidates for .txt");
        assert!(list.iter().any(|app| app["iconBase64"]
            .as_str()
            .is_some_and(|icon| !icon.is_empty())));
        let default = default_application("/etc/hosts").expect("default app");
        let info: Value = serde_json::from_str(&default).expect("default json");
        assert!(info["bundleId"].as_str().is_some_and(|id| !id.is_empty()));

        let batch: Value = serde_json::from_str(&applications_for_extensions(&[
            ".md".into(),
            ".png".into(),
            ".zip".into(),
        ]))
        .expect("batch json");
        let lists = batch.as_array().expect("batch array");
        assert_eq!(lists.len(), 3);
        for list in lists {
            assert!(
                list.as_array().is_some_and(|items| !items.is_empty()),
                "expected candidates in batch"
            );
        }
        assert!(lists[1]
            .as_array()
            .unwrap()
            .iter()
            .any(|app| app["iconBase64"]
                .as_str()
                .is_some_and(|icon| !icon.is_empty())));
    }
}
