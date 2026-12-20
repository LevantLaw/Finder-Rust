//! 插件加载与执行：读取 `plugin.json`，校验清单与匹配规则；外部插件目录会被扫描并列出。

use std::collections::{BTreeSet, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use contracts::{
    AppError, ErrorCode, InstalledPlugin, PluginCommand, PluginExecuteRequest,
    PluginExecutionResult, PluginFile, PluginManifest, PluginService, SettingsStore,
};

const DISABLED_SETTING_KEY: &str = "plugins_disabled_v1";
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

pub const TEXT_EXTENSIONS: &[&str] = &[
    "txt",
    "text",
    "md",
    "markdown",
    "log",
    "csv",
    "tsv",
    "json",
    "jsonl",
    "xml",
    "yaml",
    "yml",
    "ini",
    "conf",
    "config",
    "toml",
    "properties",
    "env",
    "editorconfig",
    "gitignore",
    "gitattributes",
    "dockerignore",
    "npmignore",
    "nfo",
    "readme",
    "rst",
    "tex",
    "adoc",
    "asciidoc",
    "org",
    "srt",
    "vtt",
    "ass",
    "ssa",
    "lrc",
    "cue",
    "sh",
    "zsh",
    "bash",
    "fish",
    "ps1",
    "cs",
    "fs",
    "vb",
    "js",
    "jsx",
    "ts",
    "tsx",
    "html",
    "htm",
    "css",
    "scss",
    "less",
    "py",
    "rb",
    "php",
    "java",
    "kt",
    "kts",
    "swift",
    "m",
    "mm",
    "h",
    "hpp",
    "c",
    "cpp",
    "go",
    "rs",
    "sql",
    "graphql",
    "gql",
    "ipynb",
    "lua",
    "r",
    "rmd",
    "scala",
    "sc",
    "clj",
    "cljs",
    "groovy",
    "gradle",
    "dart",
    "ex",
    "exs",
    "erl",
    "hrl",
    "pl",
    "pm",
    "t",
    "vim",
    "asm",
    "s",
    "f",
    "f90",
    "pas",
    "d",
    "zig",
    "sol",
    "vue",
    "svelte",
    "astro",
    "make",
    "mk",
    "cmake",
    "dockerfile",
];

pub const TEXT_NAMES: &[&str] = &[
    "README",
    "README.md",
    "README.txt",
    "CHANGELOG",
    "CHANGES",
    "NEWS",
    "LICENSE",
    "COPYING",
    "NOTICE",
    "AUTHORS",
    "CONTRIBUTORS",
    "Makefile",
    "GNUmakefile",
    "Dockerfile",
    "Containerfile",
    "Gemfile",
    "Rakefile",
    "Podfile",
    "Brewfile",
    "Procfile",
    "Vagrantfile",
];

fn extension_lower(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn is_text_file(path: &Path) -> bool {
    if TEXT_EXTENSIONS.contains(&extension_lower(path).as_str()) {
        return true;
    }
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| {
            TEXT_NAMES
                .iter()
                .any(|item| item.eq_ignore_ascii_case(name))
        })
        .unwrap_or(false)
}

pub struct PluginManager {
    settings: Option<Arc<dyn SettingsStore>>,
    plugin_dirs: Vec<PathBuf>,
}

impl PluginManager {
    pub fn new(settings: Option<Arc<dyn SettingsStore>>) -> Self {
        Self::with_dirs(settings, default_plugin_dirs())
    }

    pub fn with_dirs(settings: Option<Arc<dyn SettingsStore>>, plugin_dirs: Vec<PathBuf>) -> Self {
        Self {
            settings,
            plugin_dirs,
        }
    }

    fn disabled_ids(&self) -> BTreeSet<String> {
        self.settings
            .as_ref()
            .and_then(|settings| settings.get_setting(DISABLED_SETTING_KEY).ok().flatten())
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .map(|items| items.into_iter().collect())
            .unwrap_or_default()
    }

    fn scan(&self) -> Vec<InstalledPlugin> {
        let disabled = self.disabled_ids();
        let mut plugins = Vec::new();
        let mut seen = HashSet::new();
        for dir in &self.plugin_dirs {
            self.scan_dir(dir, &disabled, &mut seen, &mut plugins);
        }
        plugins
    }

    fn scan_dir(
        &self,
        dir: &Path,
        disabled: &BTreeSet<String>,
        seen: &mut HashSet<String>,
        plugins: &mut Vec<InstalledPlugin>,
    ) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let package_dir = entry.path();
            if !package_dir.is_dir() {
                continue;
            }
            if package_dir.file_name().and_then(|n| n.to_str()) == Some(".work") {
                continue;
            }
            let manifest_path = package_dir.join("plugin.json");
            if !manifest_path.is_file() {
                continue;
            }
            let manifest = (|| -> Result<PluginManifest, String> {
                let metadata = std::fs::metadata(&manifest_path)
                    .map_err(|e| format!("无法读取插件清单: {e}"))?;
                if metadata.len() > MAX_MANIFEST_BYTES {
                    return Err("插件清单过大".to_string());
                }
                let raw = std::fs::read_to_string(&manifest_path)
                    .map_err(|e| format!("无法读取插件清单: {e}"))?;
                let manifest = serde_json::from_str::<PluginManifest>(&raw)
                    .map_err(|e| format!("插件清单格式无效: {e}"))?;
                validate_manifest(&manifest)?;
                validate_entry(&package_dir, &manifest.entry)?;
                Ok(manifest)
            })();
            match manifest {
                Ok(manifest) => {
                    if !seen.insert(manifest.id.clone()) {
                        continue;
                    }
                    plugins.push(InstalledPlugin {
                        enabled: !disabled.contains(&manifest.id),
                        manifest,
                        running: false,
                        last_error: None,
                        source: Some(package_dir.to_string_lossy().into_owned()),
                    });
                }
                Err(err) => {
                    eprintln!("跳过无效插件 {}: {err}", package_dir.display());
                }
            }
        }
    }
}

impl PluginService for PluginManager {
    fn list_plugins(&self) -> Result<Vec<InstalledPlugin>, AppError> {
        Ok(self.scan())
    }

    fn refresh_plugins(&self) -> Result<Vec<InstalledPlugin>, AppError> {
        Ok(self.scan())
    }

    fn set_enabled(&self, plugin_id: &str, enabled: bool) -> Result<(), AppError> {
        let settings = self
            .settings
            .as_ref()
            .ok_or_else(|| AppError::new(ErrorCode::Unsupported, "当前环境无法保存插件启用状态"))?;
        let mut disabled = self.disabled_ids();
        if enabled {
            disabled.remove(plugin_id);
        } else {
            disabled.insert(plugin_id.to_string());
        }
        let list: Vec<String> = disabled.into_iter().collect();
        let raw = serde_json::to_string(&list)
            .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        settings.set_setting(DISABLED_SETTING_KEY, &raw)
    }

    fn execute(&self, request: PluginExecuteRequest) -> Result<PluginExecutionResult, AppError> {
        if request.files.is_empty() {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                "请至少选择一个本地文件",
            ));
        }
        for file in &request.files {
            if file.source != "local" || file.is_directory {
                return Err(AppError::new(ErrorCode::InvalidPath, "插件仅支持本地文件"));
            }
            let path = Path::new(&file.path);
            if !path.is_absolute() {
                return Err(AppError::new(ErrorCode::InvalidPath, "需要绝对路径"));
            }
            if !path.is_file() {
                return Err(AppError::new(
                    ErrorCode::NotFound,
                    format!("源文件不存在: {}", file.path),
                ));
            }
        }
        let plugins = self.scan();
        let plugin = plugins
            .iter()
            .find(|plugin| plugin.manifest.id == request.plugin_id)
            .ok_or_else(|| {
                AppError::new(
                    ErrorCode::NotFound,
                    format!("未找到插件: {}", request.plugin_id),
                )
            })?;
        if !plugin.enabled {
            return Err(AppError::new(ErrorCode::PermissionDenied, "插件已禁用"));
        }
        if let Some(err) = &plugin.last_error {
            return Err(AppError::new(ErrorCode::Unsupported, err.clone()));
        }
        let command = plugin
            .manifest
            .commands
            .iter()
            .find(|command| command.id == request.command_id)
            .ok_or_else(|| {
                AppError::new(
                    ErrorCode::NotFound,
                    format!("未找到插件命令: {}", request.command_id),
                )
            })?;
        if !command_matches(command, &request.files) {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                "所选文件不适用于此插件命令",
            ));
        }
        Err(AppError::new(
            ErrorCode::Unsupported,
            "外部插件执行尚未支持",
        ))
    }
}

pub fn command_matches(command: &PluginCommand, files: &[PluginFile]) -> bool {
    let rule = &command.matches;
    let count = files.len() as u32;
    if count < rule.min_selection || count > rule.max_selection {
        return false;
    }
    files.iter().all(|file| {
        if file.source != "local" || file.is_directory {
            return false;
        }
        let path = Path::new(&file.path);
        if !path.is_absolute() {
            return false;
        }
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{}", e.to_ascii_lowercase()))
            .unwrap_or_default();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        rule.extensions
            .iter()
            .any(|item| item.eq_ignore_ascii_case(&extension))
            || rule
                .file_names
                .iter()
                .any(|item| item.eq_ignore_ascii_case(name))
            || (rule.text_files && is_text_file(path))
    })
}

pub fn validate_manifest(manifest: &PluginManifest) -> Result<(), String> {
    if !valid_identifier(&manifest.id) {
        return Err("插件标识无效".to_string());
    }
    if manifest.name.trim().is_empty() || manifest.name.chars().count() > 100 {
        return Err("插件名称无效".to_string());
    }
    if manifest.version.trim().is_empty() || !valid_identifier(&manifest.version) {
        return Err("插件版本无效".to_string());
    }
    if manifest.api_version < 1 || manifest.api_version > 2 {
        return Err("插件 API 版本与当前应用不兼容".to_string());
    }
    if manifest.trial_days > 3650
        || (!manifest.paid && manifest.trial_days != 0)
        || (manifest.api_version == 1 && (manifest.paid || manifest.has_user_interface))
    {
        return Err("授权或窗口能力需要 API v2，试用天数必须在 0–3650 之间".to_string());
    }
    if manifest.commands.is_empty() || manifest.commands.len() > 100 {
        return Err("插件命令为空或数量过多".to_string());
    }
    let mut ids = HashSet::new();
    for command in &manifest.commands {
        if !valid_identifier(&command.id) || command.title.trim().is_empty() {
            return Err("插件命令声明无效".to_string());
        }
        if !ids.insert(command.id.clone()) {
            return Err("插件命令存在重复标识".to_string());
        }
        let rule = &command.matches;
        if rule.min_selection < 1
            || rule.max_selection < rule.min_selection
            || rule.max_selection > 1000
        {
            return Err("插件命令声明无效".to_string());
        }
    }
    Ok(())
}

fn valid_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() || value.len() > 128 {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

fn validate_entry(package_dir: &Path, entry: &str) -> Result<(), String> {
    if entry.trim().is_empty() {
        return Ok(());
    }
    if entry.starts_with('/') || entry.contains('\\') {
        return Err("插件入口路径无效".to_string());
    }
    let path = Path::new(entry);
    if path.components().any(|part| {
        matches!(
            part,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return Err("插件入口路径超出允许目录".to_string());
    }
    let _ = package_dir;
    Ok(())
}

pub fn default_plugin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(raw) = std::env::var("FINDER_RUST_PLUGIN_DIR") {
        for part in raw.split(':').filter(|part| !part.is_empty()) {
            dirs.push(PathBuf::from(part));
        }
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(home) = &home {
        dirs.push(
            home.join("Library")
                .join("Application Support")
                .join("Finder-Rust")
                .join("Plugins"),
        );
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(contents) = exe.parent().and_then(Path::parent) {
            dirs.push(contents.join("Resources").join("plugins"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("plugins"));
    }
    let mut seen = HashSet::new();
    dirs.retain(|dir| seen.insert(dir.clone()));
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::PluginMatch;
    use std::collections::HashMap;
    use std::sync::Mutex;

    const SAMPLE_MANIFEST: &str = r#"{
      "id":"example.simple-plugin","name":"示例","version":"1.0.0","apiVersion":2,
      "entry":"SimplePlugin.dll","commands":[{"id":"copy","title":"生成副本","match":{"extensions":[".txt"]}}]
    }"#;

    #[derive(Default)]
    struct MemorySettings {
        values: Mutex<HashMap<String, String>>,
    }

    impl SettingsStore for MemorySettings {
        fn get_setting(&self, key: &str) -> Result<Option<String>, AppError> {
            Ok(self.values.lock().unwrap().get(key).cloned())
        }
        fn set_setting(&self, key: &str, value: &str) -> Result<(), AppError> {
            self.values
                .lock()
                .unwrap()
                .insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn get_directory_preferences(&self, _path: &str) -> Result<Option<String>, AppError> {
            Ok(None)
        }
        fn save_directory_preferences(&self, _path: &str, _json: &str) -> Result<(), AppError> {
            Ok(())
        }
        fn remove_directory_preferences(&self, _path: &str) -> Result<(), AppError> {
            Ok(())
        }
    }

    #[test]
    fn matches_extension_filename_and_text_files() {
        let command = PluginCommand {
            id: "copy".into(),
            title: "生成副本".into(),
            icon: "document".into(),
            matches: PluginMatch {
                extensions: vec![".doc".into(), ".docx".into()],
                file_names: vec!["README".into()],
                text_files: true,
                min_selection: 1,
                max_selection: 100,
            },
        };
        let file = |path: &str| PluginFile {
            path: path.into(),
            source: "local".into(),
            is_directory: false,
        };
        assert!(command_matches(&command, &[file("/tmp/a.docx")]));
        assert!(command_matches(&command, &[file("/tmp/README")]));
        assert!(command_matches(&command, &[file("/tmp/notes.txt")]));
        assert!(!command_matches(&command, &[file("/tmp/image.png")]));
        assert!(!command_matches(
            &command,
            &[PluginFile {
                path: "/tmp/a.docx".into(),
                source: "remote".into(),
                is_directory: false,
            }]
        ));
    }

    #[test]
    fn scans_external_plugin_and_persists_enabled_state() {
        let root =
            std::env::temp_dir().join(format!("finder-rust-plugin-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let package = root.join("sample");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("plugin.json"), SAMPLE_MANIFEST).unwrap();
        let settings = Arc::new(MemorySettings::default());
        let manager = PluginManager::with_dirs(Some(settings.clone()), vec![root.clone()]);
        let plugins = manager.list_plugins().unwrap();
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].manifest.id, "example.simple-plugin");
        manager.set_enabled("example.simple-plugin", false).unwrap();
        let plugins = manager.list_plugins().unwrap();
        let sample = plugins
            .iter()
            .find(|p| p.manifest.id == "example.simple-plugin")
            .unwrap();
        assert!(!sample.enabled);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn execute_rejects_disabled_mismatched_and_unknown_plugins() {
        let root = std::env::temp_dir().join(format!(
            "finder-rust-plugin-reject-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let package = root.join("sample");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("plugin.json"), SAMPLE_MANIFEST).unwrap();
        let source = root.join("note.txt");
        std::fs::write(&source, "hello plugin").unwrap();
        let settings = Arc::new(MemorySettings::default());
        let manager = PluginManager::with_dirs(Some(settings), vec![root.clone()]);
        let request = |plugin: &str, command: &str| PluginExecuteRequest {
            plugin_id: plugin.into(),
            command_id: command.into(),
            files: vec![PluginFile {
                path: source.to_string_lossy().into_owned(),
                source: "local".into(),
                is_directory: false,
            }],
            output_dir: Some(root.to_string_lossy().into_owned()),
        };
        assert!(manager
            .execute(request("example.simple-plugin", "copy"))
            .is_err());
        manager.set_enabled("example.simple-plugin", false).unwrap();
        assert!(manager
            .execute(request("example.simple-plugin", "copy"))
            .is_err());
        assert!(manager.execute(request("missing.plugin", "copy")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_invalid_manifest() {
        let mut manifest: PluginManifest = serde_json::from_str(SAMPLE_MANIFEST).unwrap();
        manifest.id = "../bad".into();
        assert!(validate_manifest(&manifest).is_err());
        let mut manifest: PluginManifest = serde_json::from_str(SAMPLE_MANIFEST).unwrap();
        manifest.commands.push(manifest.commands[0].clone());
        assert!(validate_manifest(&manifest).is_err());
    }
}
