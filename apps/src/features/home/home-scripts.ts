// 工作台脚本命令：按脚本路径保存多条命令。

export const HOME_SCRIPT_COMMANDS_KEY = "home_script_commands_v1";

export type HomeScriptMenuIcon = "none" | "start" | "stop";

export type HomeScriptCommand = {
  id: string;
  name: string;
  command: string;
  shell: string;
  workingDirectory: string;
  menuIcon: HomeScriptMenuIcon;
};

export const SCRIPT_SHELLS = ["/bin/zsh", "/bin/bash", "/bin/sh"] as const;
export const MAX_SCRIPT_COMMANDS = 32;
export const MAX_SCRIPT_NAME = 80;
export const MAX_SCRIPT_COMMAND = 16384;

const SCRIPT_EXTENSIONS = [
  ".sh", ".bash", ".zsh", ".command", ".py", ".js", ".mjs", ".cjs",
  ".scpt", ".applescript", ".ts", ".rb", ".pl", ".php", ".ps1", ".lua", ".fish",
];

const MENU_ICONS: HomeScriptMenuIcon[] = ["none", "start", "stop"];

export function scriptExtension(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot).toLowerCase() : "";
}

export function isScriptPath(path: string): boolean {
  return SCRIPT_EXTENSIONS.includes(scriptExtension(path));
}

export function defaultScriptCommand(path: string): string {
  switch (scriptExtension(path)) {
    case ".scpt":
    case ".applescript":
      return 'osascript "$SCRIPT"';
    case ".py":
      return 'python3 "$SCRIPT"';
    case ".js":
    case ".mjs":
    case ".cjs":
      return 'node "$SCRIPT"';
    case ".ts":
      return 'tsx "$SCRIPT"';
    case ".rb":
      return 'ruby "$SCRIPT"';
    case ".pl":
      return 'perl "$SCRIPT"';
    case ".php":
      return 'php "$SCRIPT"';
    case ".ps1":
      return 'pwsh -File "$SCRIPT"';
    case ".lua":
      return 'lua "$SCRIPT"';
    case ".fish":
      return 'fish "$SCRIPT"';
    case ".bash":
      return '/bin/bash "$SCRIPT"';
    case ".zsh":
    case ".command":
      return '/bin/zsh "$SCRIPT"';
    default:
      return '/bin/sh "$SCRIPT"';
  }
}

export function normalizeScriptPath(path: string): string | null {
  const trimmed = path.trim();
  if (!trimmed.startsWith("/")) return null;
  const normalized = trimmed.replace(/\/+$/, "");
  return normalized === "" ? "/" : normalized;
}

export function newScriptCommand(path: string, name = "运行"): HomeScriptCommand {
  return {
    id: `${Date.now().toString(16)}${Math.random().toString(16).slice(2, 10)}`,
    name,
    command: defaultScriptCommand(path),
    shell: "/bin/zsh",
    workingDirectory: "",
    menuIcon: "none",
  };
}

function parseIcon(value: unknown): HomeScriptMenuIcon {
  if (typeof value === "number") return MENU_ICONS[value] ?? "none";
  const text = String(value ?? "").toLowerCase();
  if (text === "start" || text === "1") return "start";
  if (text === "stop" || text === "2") return "stop";
  return "none";
}

function parseCommand(raw: unknown, path: string): HomeScriptCommand | null {
  if (!raw || typeof raw !== "object") return null;
  const obj = raw as Record<string, unknown>;
  const pick = (...keys: string[]) => {
    for (const key of keys) if (key in obj) return obj[key];
    return undefined;
  };
  const command = typeof pick("Command", "command") === "string" ? String(pick("Command", "command")) : "";
  const fallback = newScriptCommand(path);
  return {
    id: typeof pick("Id", "id") === "string" ? String(pick("Id", "id")) : fallback.id,
    name: typeof pick("Name", "name") === "string" ? String(pick("Name", "name")) : fallback.name,
    command,
    shell: typeof pick("Shell", "shell") === "string" ? String(pick("Shell", "shell")) : "/bin/zsh",
    workingDirectory:
      typeof pick("WorkingDirectory", "workingDirectory") === "string"
        ? String(pick("WorkingDirectory", "workingDirectory"))
        : "",
    menuIcon: parseIcon(pick("MenuIcon", "menuIcon")),
  };
}

export type ScriptCommandMap = Record<string, HomeScriptCommand[]>;

/** 读取保存的字典；损坏或非绝对路径的条目直接忽略。 */
export function parseScriptCommands(raw: string | null | undefined): ScriptCommandMap {
  if (!raw) return {};
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    const result: ScriptCommandMap = {};
    for (const [key, value] of Object.entries(parsed as Record<string, unknown>)) {
      const path = normalizeScriptPath(key);
      if (!path || !Array.isArray(value)) continue;
      const list = value
        .map((item) => parseCommand(item, path))
        .filter((item): item is HomeScriptCommand => item !== null)
        .slice(0, MAX_SCRIPT_COMMANDS);
      if (list.length > 0) result[path] = list;
    }
    return result;
  } catch {
    return {};
  }
}

export function serializeScriptCommands(map: ScriptCommandMap): string {
  const out: Record<string, unknown[]> = {};
  for (const [path, commands] of Object.entries(map)) {
    if (!commands.length) continue;
    out[path] = commands.map((command) => ({
      Id: command.id,
      Name: command.name,
      Command: command.command,
      Shell: command.shell,
      WorkingDirectory: command.workingDirectory,
      MenuIcon: MENU_ICONS.indexOf(command.menuIcon),
    }));
  }
  return JSON.stringify(out);
}

export function commandsForPath(map: ScriptCommandMap, path: string): HomeScriptCommand[] {
  const key = normalizeScriptPath(path);
  return key ? map[key] ?? [] : [];
}

export type ScriptCommandError =
  | "invalid_name"
  | "invalid_command"
  | "invalid_shell"
  | "too_many"
  | "duplicate_name"
  | "duplicate_id";

export function validateScriptCommand(command: HomeScriptCommand): ScriptCommandError | null {
  const name = command.name.trim();
  if (!name || name.length > MAX_SCRIPT_NAME) return "invalid_name";
  if (!command.command.trim() || command.command.length > MAX_SCRIPT_COMMAND || command.command.includes("\0")) {
    return "invalid_command";
  }
  if (!SCRIPT_SHELLS.includes(command.shell as (typeof SCRIPT_SHELLS)[number])) return "invalid_shell";
  return null;
}

/** 校验并写回指定路径的命令列表；空列表表示删除该路径的配置。 */
export function saveScriptCommands(
  map: ScriptCommandMap,
  path: string,
  commands: readonly HomeScriptCommand[],
): { map: ScriptCommandMap; error?: ScriptCommandError } {
  const key = normalizeScriptPath(path);
  if (!key) return { map, error: "invalid_command" };
  const cleaned = commands.map((command) => ({
    ...command,
    name: command.name.trim(),
    workingDirectory: command.workingDirectory.trim(),
  }));
  if (cleaned.length > MAX_SCRIPT_COMMANDS) return { map, error: "too_many" };
  for (const command of cleaned) {
    const error = validateScriptCommand(command);
    if (error) return { map, error };
  }
  const names = new Set(cleaned.map((command) => command.name.toLowerCase()));
  if (names.size !== cleaned.length) return { map, error: "duplicate_name" };
  if (cleaned.some((command) => !command.id.trim()) || new Set(cleaned.map((command) => command.id)).size !== cleaned.length) {
    return { map, error: "duplicate_id" };
  }
  const next = { ...map };
  if (cleaned.length === 0) delete next[key];
  else next[key] = cleaned;
  return { map: next };
}
