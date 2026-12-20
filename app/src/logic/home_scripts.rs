//! 主页脚本命令模型、校验与 JSON 存取（对应 `apps/src/features/home/home-scripts.ts`）。
//!
//! 仅依赖标准库与 `logic/json`。`newScriptCommand` 原本用 `Date.now()` 加随机数生成 id，
//! 这里改用时钟纳秒加原子计数，只保证非空且唯一。

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::json::{self, JsonValue};

pub const HOME_SCRIPT_COMMANDS_KEY: &str = "home_script_commands_v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeScriptMenuIcon {
    None,
    Start,
    Stop,
}

impl HomeScriptMenuIcon {
    /// 序列化用的数字枚举下标，对应 TS 的 `MENU_ICONS.indexOf`。
    pub fn index(self) -> usize {
        match self {
            HomeScriptMenuIcon::None => 0,
            HomeScriptMenuIcon::Start => 1,
            HomeScriptMenuIcon::Stop => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeScriptCommand {
    pub id: String,
    pub name: String,
    pub command: String,
    pub shell: String,
    pub working_directory: String,
    pub menu_icon: HomeScriptMenuIcon,
}

pub const SCRIPT_SHELLS: [&str; 3] = ["/bin/zsh", "/bin/bash", "/bin/sh"];
pub const MAX_SCRIPT_COMMANDS: usize = 32;
pub const MAX_SCRIPT_NAME: usize = 80;
pub const MAX_SCRIPT_COMMAND: usize = 16384;

const SCRIPT_EXTENSIONS: [&str; 17] = [
    ".sh",
    ".bash",
    ".zsh",
    ".command",
    ".py",
    ".js",
    ".mjs",
    ".cjs",
    ".scpt",
    ".applescript",
    ".ts",
    ".rb",
    ".pl",
    ".php",
    ".ps1",
    ".lua",
    ".fish",
];

/// 取路径最后一段的扩展名（小写）；点开头且无其他点视为无扩展名。
pub fn script_extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or("");
    match name.rfind('.') {
        Some(dot) if dot > 0 => name[dot..].to_lowercase(),
        _ => String::new(),
    }
}

pub fn is_script_path(path: &str) -> bool {
    let ext = script_extension(path);
    SCRIPT_EXTENSIONS.contains(&ext.as_str())
}

pub fn default_script_command(path: &str) -> String {
    match script_extension(path).as_str() {
        ".scpt" | ".applescript" => "osascript \"$SCRIPT\"".to_owned(),
        ".py" => "python3 \"$SCRIPT\"".to_owned(),
        ".js" | ".mjs" | ".cjs" => "node \"$SCRIPT\"".to_owned(),
        ".ts" => "tsx \"$SCRIPT\"".to_owned(),
        ".rb" => "ruby \"$SCRIPT\"".to_owned(),
        ".pl" => "perl \"$SCRIPT\"".to_owned(),
        ".php" => "php \"$SCRIPT\"".to_owned(),
        ".ps1" => "pwsh -File \"$SCRIPT\"".to_owned(),
        ".lua" => "lua \"$SCRIPT\"".to_owned(),
        ".fish" => "fish \"$SCRIPT\"".to_owned(),
        ".bash" => "/bin/bash \"$SCRIPT\"".to_owned(),
        ".zsh" | ".command" => "/bin/zsh \"$SCRIPT\"".to_owned(),
        _ => "/bin/sh \"$SCRIPT\"".to_owned(),
    }
}

pub fn normalize_script_path(path: &str) -> Option<String> {
    let trimmed = path.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    let normalized = trimmed.trim_end_matches('/');
    Some(if normalized.is_empty() {
        "/".to_owned()
    } else {
        normalized.to_owned()
    })
}

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

fn generate_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:x}{seq:x}")
}

pub fn new_script_command(path: &str) -> HomeScriptCommand {
    new_script_command_with_name(path, "运行")
}

pub fn new_script_command_with_name(path: &str, name: &str) -> HomeScriptCommand {
    HomeScriptCommand {
        id: generate_id(),
        name: name.to_owned(),
        command: default_script_command(path),
        shell: "/bin/zsh".to_owned(),
        working_directory: String::new(),
        menu_icon: HomeScriptMenuIcon::None,
    }
}

fn parse_icon(value: Option<&JsonValue>) -> HomeScriptMenuIcon {
    match value {
        Some(JsonValue::Number(number)) if *number == 1.0 => HomeScriptMenuIcon::Start,
        Some(JsonValue::Number(number)) if *number == 2.0 => HomeScriptMenuIcon::Stop,
        Some(JsonValue::String(text)) => match text.to_lowercase().as_str() {
            "start" | "1" => HomeScriptMenuIcon::Start,
            "stop" | "2" => HomeScriptMenuIcon::Stop,
            _ => HomeScriptMenuIcon::None,
        },
        _ => HomeScriptMenuIcon::None,
    }
}

fn parse_command(raw: &JsonValue, _path: &str) -> Option<HomeScriptCommand> {
    let obj = raw.as_object()?;
    let pick = |keys: &[&str]| -> Option<&JsonValue> {
        for key in keys {
            if let Some(value) = obj.get(*key) {
                return Some(value);
            }
        }
        None
    };
    let command = pick(&["Command", "command"])
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_owned();
    let id = pick(&["Id", "id"])
        .and_then(JsonValue::as_str)
        .map(str::to_owned)
        .unwrap_or_else(generate_id);
    let name = pick(&["Name", "name"])
        .and_then(JsonValue::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| "运行".to_owned());
    let shell = pick(&["Shell", "shell"])
        .and_then(JsonValue::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| "/bin/zsh".to_owned());
    let working_directory = pick(&["WorkingDirectory", "workingDirectory"])
        .and_then(JsonValue::as_str)
        .map(str::to_owned)
        .unwrap_or_default();
    let menu_icon = parse_icon(pick(&["MenuIcon", "menuIcon"]));
    Some(HomeScriptCommand {
        id,
        name,
        command,
        shell,
        working_directory,
        menu_icon,
    })
}

pub type ScriptCommandMap = BTreeMap<String, Vec<HomeScriptCommand>>;

/// 读取保存的字典；损坏或非绝对路径的条目直接忽略。
pub fn parse_script_commands(raw: Option<&str>) -> ScriptCommandMap {
    let Some(raw) = raw else {
        return ScriptCommandMap::new();
    };
    if raw.is_empty() {
        return ScriptCommandMap::new();
    }
    let Some(parsed) = json::parse(raw) else {
        return ScriptCommandMap::new();
    };
    let Some(obj) = parsed.as_object() else {
        return ScriptCommandMap::new();
    };
    let mut result = ScriptCommandMap::new();
    for (key, value) in obj {
        let Some(path) = normalize_script_path(key) else {
            continue;
        };
        let Some(items) = value.as_array() else {
            continue;
        };
        let list: Vec<HomeScriptCommand> = items
            .iter()
            .filter_map(|item| parse_command(item, &path))
            .take(MAX_SCRIPT_COMMANDS)
            .collect();
        if !list.is_empty() {
            result.insert(path, list);
        }
    }
    result
}

pub fn serialize_script_commands(map: &ScriptCommandMap) -> String {
    let mut out = String::from("{");
    let mut first_path = true;
    for (path, commands) in map {
        if commands.is_empty() {
            continue;
        }
        if !first_path {
            out.push(',');
        }
        first_path = false;
        out.push_str(&json::quote(path));
        out.push_str(":[");
        for (index, command) in commands.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"Id\":{},\"Name\":{},\"Command\":{},\"Shell\":{},\"WorkingDirectory\":{},\"MenuIcon\":{}}}",
                json::quote(&command.id),
                json::quote(&command.name),
                json::quote(&command.command),
                json::quote(&command.shell),
                json::quote(&command.working_directory),
                command.menu_icon.index(),
            ));
        }
        out.push(']');
    }
    out.push('}');
    out
}

pub fn commands_for_path(map: &ScriptCommandMap, path: &str) -> Vec<HomeScriptCommand> {
    match normalize_script_path(path) {
        Some(key) => map.get(&key).cloned().unwrap_or_default(),
        None => Vec::new(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptCommandError {
    InvalidName,
    InvalidCommand,
    InvalidShell,
    TooMany,
    DuplicateName,
    DuplicateId,
}

impl ScriptCommandError {
    pub fn as_str(self) -> &'static str {
        match self {
            ScriptCommandError::InvalidName => "invalid_name",
            ScriptCommandError::InvalidCommand => "invalid_command",
            ScriptCommandError::InvalidShell => "invalid_shell",
            ScriptCommandError::TooMany => "too_many",
            ScriptCommandError::DuplicateName => "duplicate_name",
            ScriptCommandError::DuplicateId => "duplicate_id",
        }
    }
}

pub fn validate_script_command(command: &HomeScriptCommand) -> Option<ScriptCommandError> {
    let name = command.name.trim();
    if name.is_empty() || name.chars().count() > MAX_SCRIPT_NAME {
        return Some(ScriptCommandError::InvalidName);
    }
    if command.command.trim().is_empty()
        || command.command.chars().count() > MAX_SCRIPT_COMMAND
        || command.command.contains('\0')
    {
        return Some(ScriptCommandError::InvalidCommand);
    }
    if !SCRIPT_SHELLS.contains(&command.shell.as_str()) {
        return Some(ScriptCommandError::InvalidShell);
    }
    None
}

pub struct SaveScriptCommandsResult {
    pub map: ScriptCommandMap,
    pub error: Option<ScriptCommandError>,
}

/// 校验并写回指定路径的命令列表；空列表表示删除该路径的配置。
pub fn save_script_commands(
    map: &ScriptCommandMap,
    path: &str,
    commands: &[HomeScriptCommand],
) -> SaveScriptCommandsResult {
    let fail = |error: ScriptCommandError| SaveScriptCommandsResult {
        map: map.clone(),
        error: Some(error),
    };
    let Some(key) = normalize_script_path(path) else {
        return fail(ScriptCommandError::InvalidCommand);
    };
    let cleaned: Vec<HomeScriptCommand> = commands
        .iter()
        .map(|command| HomeScriptCommand {
            name: command.name.trim().to_owned(),
            working_directory: command.working_directory.trim().to_owned(),
            ..command.clone()
        })
        .collect();
    if cleaned.len() > MAX_SCRIPT_COMMANDS {
        return fail(ScriptCommandError::TooMany);
    }
    for command in &cleaned {
        if let Some(error) = validate_script_command(command) {
            return fail(error);
        }
    }
    let names: HashSet<String> = cleaned
        .iter()
        .map(|command| command.name.to_lowercase())
        .collect();
    if names.len() != cleaned.len() {
        return fail(ScriptCommandError::DuplicateName);
    }
    let ids: HashSet<&str> = cleaned.iter().map(|command| command.id.as_str()).collect();
    if cleaned.iter().any(|command| command.id.trim().is_empty()) || ids.len() != cleaned.len() {
        return fail(ScriptCommandError::DuplicateId);
    }
    let mut next = map.clone();
    if cleaned.is_empty() {
        next.remove(&key);
    } else {
        next.insert(key, cleaned);
    }
    SaveScriptCommandsResult {
        map: next,
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_detection_and_default_command() {
        assert!(is_script_path("/a/run.py"));
        assert!(is_script_path("/a/run.SH"));
        assert!(!is_script_path("/a/readme.txt"));
        assert_eq!(default_script_command("/a/run.py"), "python3 \"$SCRIPT\"");
        assert_eq!(
            default_script_command("/a/run.command"),
            "/bin/zsh \"$SCRIPT\""
        );
        assert_eq!(
            default_script_command("/a/run.unknown"),
            "/bin/sh \"$SCRIPT\""
        );
        assert_eq!(
            normalize_script_path("/Users/me/demo.py/"),
            Some("/Users/me/demo.py".to_owned())
        );
        assert_eq!(normalize_script_path("///"), Some("/".to_owned()));
        assert_eq!(normalize_script_path("relative.sh"), None);
    }

    #[test]
    fn script_commands_roundtrip_pascal_and_validation() {
        let command = new_script_command_with_name("/Users/me/demo.py", "运行");
        let saved = save_script_commands(
            &ScriptCommandMap::new(),
            "/Users/me/demo.py/",
            std::slice::from_ref(&command),
        );
        assert_eq!(saved.error, None);
        assert_eq!(commands_for_path(&saved.map, "/Users/me/demo.py").len(), 1);
        let raw = serialize_script_commands(&saved.map);
        let stored = json::parse(&raw).unwrap();
        let entry = &stored.as_object().unwrap()["/Users/me/demo.py"]
            .as_array()
            .unwrap()[0];
        let entry = entry.as_object().unwrap();
        assert_eq!(entry["Name"].as_str(), Some("运行"));
        assert_eq!(entry["MenuIcon"].as_f64(), Some(0.0));
        assert_eq!(parse_script_commands(Some(&raw)), saved.map);

        let bad_shell = save_script_commands(
            &ScriptCommandMap::new(),
            "/a.py",
            &[HomeScriptCommand {
                shell: "/bin/fish".to_owned(),
                ..command.clone()
            }],
        );
        assert_eq!(bad_shell.error, Some(ScriptCommandError::InvalidShell));
        let empty_name = save_script_commands(
            &ScriptCommandMap::new(),
            "/a.py",
            &[HomeScriptCommand {
                name: "  ".to_owned(),
                ..command.clone()
            }],
        );
        assert_eq!(empty_name.error, Some(ScriptCommandError::InvalidName));
        let duplicate = save_script_commands(
            &ScriptCommandMap::new(),
            "/a.py",
            &[
                command.clone(),
                HomeScriptCommand {
                    id: "other".to_owned(),
                    ..command.clone()
                },
            ],
        );
        assert_eq!(duplicate.error, Some(ScriptCommandError::DuplicateName));
        let too_many: Vec<HomeScriptCommand> = (0..33)
            .map(|index| HomeScriptCommand {
                id: format!("id{index}"),
                name: format!("n{index}"),
                ..command.clone()
            })
            .collect();
        let too_many = save_script_commands(&ScriptCommandMap::new(), "/a.py", &too_many);
        assert_eq!(too_many.error, Some(ScriptCommandError::TooMany));
        let removed = save_script_commands(&saved.map, "/Users/me/demo.py", &[]);
        assert_eq!(removed.error, None);
        assert!(commands_for_path(&removed.map, "/Users/me/demo.py").is_empty());
    }

    #[test]
    fn parse_script_commands_corrupt_and_camelcase() {
        assert!(parse_script_commands(Some("not json")).is_empty());
        let parsed = parse_script_commands(Some(
            r#"{"/x.sh":[{"id":"1","name":"A","command":"echo hi","shell":"/bin/sh","workingDirectory":"","menuIcon":"start"}]}"#,
        ));
        assert_eq!(parsed["/x.sh"][0].menu_icon, HomeScriptMenuIcon::Start);
    }
}
