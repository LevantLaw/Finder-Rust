// 工作台的纯逻辑：模块开关读写、收件箱过滤、路径与时间格式化，便于单测。

export type HomeModuleId = "storage" | "workspaces" | "inbox" | "collections";
export type CollectionViewMode = "list" | "grid";
export type InboxFilter = "all" | "downloads" | "edited";

export type HomePrefs = {
  showStorage: boolean;
  showWorkspaces: boolean;
  showInbox: boolean;
  showCollections: boolean;
  collectionViewMode: CollectionViewMode;
};

export const HOME_SECTIONS_KEY = "home_modules_v1";

export const DEFAULT_HOME_PREFS: HomePrefs = {
  showStorage: true,
  showWorkspaces: true,
  showInbox: true,
  showCollections: true,
  collectionViewMode: "list",
};

const MODULE_IDS: HomeModuleId[] = ["storage", "workspaces", "inbox", "collections"];

function readBool(value: unknown, fallback: boolean): boolean {
  return typeof value === "boolean" ? value : fallback;
}

/** 兼容对象格式（ShowStorage 等 PascalCase）与早期数组格式；损坏时回退默认值。 */
export function parseHomePrefs(raw: string | null | undefined): HomePrefs {
  if (!raw) return DEFAULT_HOME_PREFS;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (Array.isArray(parsed)) {
      const ids = new Set(parsed.filter((id): id is string => typeof id === "string"));
      return {
        showStorage: ids.has("storage"),
        showWorkspaces: ids.has("workspaces"),
        showInbox: ids.has("inbox"),
        showCollections: ids.has("collections"),
        collectionViewMode: "list",
      };
    }
    if (!parsed || typeof parsed !== "object") return DEFAULT_HOME_PREFS;
    const obj = parsed as Record<string, unknown>;
    const pick = (...keys: string[]) => {
      for (const key of keys) {
        if (key in obj) return obj[key];
      }
      return undefined;
    };
    const mode = String(pick("CollectionViewMode", "collectionViewMode") ?? "").toLowerCase();
    return {
      showStorage: readBool(pick("ShowStorage", "showStorage"), DEFAULT_HOME_PREFS.showStorage),
      showWorkspaces: readBool(pick("ShowWorkspaces", "showWorkspaces"), DEFAULT_HOME_PREFS.showWorkspaces),
      showInbox: readBool(pick("ShowInbox", "showInbox"), DEFAULT_HOME_PREFS.showInbox),
      showCollections: readBool(pick("ShowCollections", "showCollections"), DEFAULT_HOME_PREFS.showCollections),
      collectionViewMode: mode === "grid" ? "grid" : "list",
    };
  } catch {
    return DEFAULT_HOME_PREFS;
  }
}

/** 写回同结构的对象，保持字段格式稳定。 */
export function serializeHomePrefs(prefs: HomePrefs): string {
  return JSON.stringify({
    ShowStorage: prefs.showStorage,
    ShowWorkspaces: prefs.showWorkspaces,
    ShowInbox: prefs.showInbox,
    ShowCollections: prefs.showCollections,
    CollectionViewMode: prefs.collectionViewMode,
  });
}

export function toggleHomeModule(prefs: HomePrefs, id: HomeModuleId): HomePrefs {
  switch (id) {
    case "storage":
      return { ...prefs, showStorage: !prefs.showStorage };
    case "workspaces":
      return { ...prefs, showWorkspaces: !prefs.showWorkspaces };
    case "inbox":
      return { ...prefs, showInbox: !prefs.showInbox };
    case "collections":
      return { ...prefs, showCollections: !prefs.showCollections };
  }
}

export function isModuleVisible(prefs: HomePrefs, id: HomeModuleId): boolean {
  switch (id) {
    case "storage":
      return prefs.showStorage;
    case "workspaces":
      return prefs.showWorkspaces;
    case "inbox":
      return prefs.showInbox;
    case "collections":
      return prefs.showCollections;
  }
}

export function allModulesHidden(prefs: HomePrefs): boolean {
  return MODULE_IDS.every((id) => !isModuleVisible(prefs, id));
}

export function withCollectionViewMode(prefs: HomePrefs, mode: CollectionViewMode): HomePrefs {
  return prefs.collectionViewMode === mode ? prefs : { ...prefs, collectionViewMode: mode };
}

/** 路径位于某个 Downloads 目录下（不含 Downloads 目录本身）。 */
export function isDownloadsPath(path: string): boolean {
  const parts = path.split("/").filter(Boolean);
  return parts.slice(0, -1).some((part) => part.toLowerCase() === "downloads");
}

export function filterInboxPaths(paths: readonly string[], filter: InboxFilter): string[] {
  if (filter === "downloads") return paths.filter(isDownloadsPath);
  if (filter === "edited") return paths.filter((path) => !isDownloadsPath(path));
  return [...paths];
}

export function basename(path: string): string {
  const parts = path.split("/").filter(Boolean);
  return parts[parts.length - 1] ?? "/";
}

export function parentDirectory(path: string): string {
  const trimmed = path.length > 1 ? path.replace(/\/+$/, "") : path;
  if (trimmed === "/") return "/";
  const index = trimmed.lastIndexOf("/");
  return index <= 0 ? "/" : trimmed.slice(0, index);
}

/** 格式化父目录路径：家目录下显示为 ~ 开头。 */
export function formatParentPath(fullPath: string, homeDir: string | null | undefined): string {
  if (!fullPath.trim()) return "";
  const parent = parentDirectory(fullPath);
  if (!homeDir) return parent;
  const home = homeDir.length > 1 ? homeDir.replace(/\/+$/, "") : homeDir;
  if (parent === home) return "~";
  if (parent.startsWith(`${home}/`)) return `~${parent.slice(home.length)}`;
  return parent;
}

/** 合并常用目录来源并去重，保持来源优先级。 */
export function buildFrequentFolders(
  sources: readonly (readonly string[])[],
  excluded: ReadonlySet<string>,
  limit = 5,
): string[] {
  const result: string[] = [];
  const seen = new Set<string>();
  for (const list of sources) {
    for (const path of list) {
      if (!path || seen.has(path) || excluded.has(path)) continue;
      seen.add(path);
      result.push(path);
      if (result.length >= limit) return result;
    }
  }
  return result;
}

export type RelativeTime =
  | { kind: "none" }
  | { kind: "key"; key: string; args: unknown[] }
  | { kind: "text"; text: string };

/** 格式化添加时间：最近添加 / N 分钟前 / N 小时前 / N 天前 / 日期。 */
export function formatAddedTime(ms: number | null | undefined, now: number): RelativeTime {
  if (ms == null || !Number.isFinite(ms) || ms <= 0) return { kind: "none" };
  const elapsed = now - ms;
  if (elapsed < 60_000) return { kind: "key", key: "ui.615", args: [] };
  if (elapsed < 3_600_000) return { kind: "key", key: "ui.616", args: [Math.floor(elapsed / 60_000)] };
  if (elapsed < 86_400_000) return { kind: "key", key: "ui.617", args: [Math.floor(elapsed / 3_600_000)] };
  if (elapsed < 7 * 86_400_000) return { kind: "key", key: "ui.618", args: [Math.floor(elapsed / 86_400_000)] };
  const date = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return { kind: "text", text: `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}` };
}
