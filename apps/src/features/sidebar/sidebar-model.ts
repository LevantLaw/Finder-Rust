// 侧栏偏好：分区展开/折叠状态、宽度与固定文件夹顺序。
// 纯函数集中在这里，便于单测；读写 localStorage 由组件负责。

export type SidebarPrefs = {
  width: number;
  collapsed: Record<string, boolean>;
  pins: string[];
};

export const DEFAULT_PREFS: SidebarPrefs = {
  width: 220,
  collapsed: {},
  pins: [],
};

export const MIN_WIDTH = 150;
export const MAX_WIDTH = 300;

export function clampWidth(width: number): number {
  if (!Number.isFinite(width)) return DEFAULT_PREFS.width;
  return Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, Math.round(width)));
}

/** 从 localStorage 的原始字符串恢复偏好；损坏或缺失时回退默认值。 */
export function loadPrefs(raw: string | null): SidebarPrefs {
  if (!raw) return DEFAULT_PREFS;
  try {
    const parsed = JSON.parse(raw) as Partial<SidebarPrefs>;
    return {
      width: clampWidth(typeof parsed.width === "number" ? parsed.width : DEFAULT_PREFS.width),
      collapsed:
        parsed.collapsed && typeof parsed.collapsed === "object"
          ? Object.fromEntries(Object.entries(parsed.collapsed).map(([k, v]) => [k, Boolean(v)]))
          : {},
      pins: Array.isArray(parsed.pins)
        ? parsed.pins.filter((p): p is string => typeof p === "string" && p.startsWith("/"))
        : [],
    };
  } catch {
    return DEFAULT_PREFS;
  }
}

export function serializePrefs(prefs: SidebarPrefs): string {
  return JSON.stringify(prefs);
}

export function toggleSectionCollapsed(collapsed: Record<string, boolean>, sectionId: string): Record<string, boolean> {
  return { ...collapsed, [sectionId]: !collapsed[sectionId] };
}

/** 把固定文件夹从 from 移到 to；越界返回原数组。 */
export function movePin(pins: string[], from: number, to: number): string[] {
  if (from === to || from < 0 || to < 0 || from >= pins.length || to >= pins.length) return pins;
  const next = [...pins];
  const [moved] = next.splice(from, 1);
  if (moved === undefined) return pins;
  next.splice(to, 0, moved);
  return next;
}

export function addPin(pins: string[], path: string): string[] {
  return pins.includes(path) ? pins : [...pins, path];
}

export function removePin(pins: string[], path: string): string[] {
  return pins.filter((p) => p !== path);
}

export function folderName(path: string): string {
  const parts = path.split("/").filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

export type CloudService = "icloud" | "onedrive" | "google-drive" | "dropbox" | "cloud";

/** 根据云盘条目原始 label/path 判断服务类型，用于查找对应的原生应用图标。 */
export function cloudServiceFor(item: { label?: string | null; path?: string | null }): CloudService {
  const label = (item.label ?? "").toLowerCase();
  const path = (item.path ?? "").toLowerCase();
  if (
    label === "ui.760" ||
    label.includes("icloud") ||
    path.includes("com~apple~clouddocs") ||
    path.includes("icloud")
  ) {
    return "icloud";
  }
  if (label.includes("onedrive") || path.includes("onedrive")) return "onedrive";
  if (
    label.includes("google drive") ||
    label.includes("googledrive") ||
    label.includes("google-drive") ||
    path.includes("google drive") ||
    path.includes("googledrive") ||
    path.includes("google-drive")
  ) {
    return "google-drive";
  }
  if (label.includes("dropbox") || path.includes("dropbox")) return "dropbox";
  return "cloud";
}

// ---- 常用位置与固定目录的统一顺序（sidebar_favorites_order） ----

export const FAVORITES_ORDER_KEY = "sidebar_favorites_order";
export const PIN_TOKEN_PREFIX = "pin:";
/** 从文件列表拖到侧栏时携带路径的自定义 MIME。 */
export const FAVORITE_PATH_MIME = "application/x-finder-rust-path";

export const DEFAULT_FAVORITE_ORDER = [
  "trash",
  "home",
  "applications",
  "desktop",
  "documents",
  "downloads",
  "pictures",
  "music",
  "movies",
];

export function pinToken(path: string): string {
  return `${PIN_TOKEN_PREFIX}${path}`;
}

export function isPinToken(token: string): boolean {
  return token.startsWith(PIN_TOKEN_PREFIX);
}

export function pinPathFromToken(token: string): string {
  return token.slice(PIN_TOKEN_PREFIX.length);
}

/** 解析 `sidebar_favorites_order`：逗号分隔，内置 id 或 `pin:<path>`，去重并补齐缺失的内置项。 */
export function parseFavoriteOrder(raw: string | null): string[] {
  const parsed = (raw ?? "")
    .split(",")
    .map((item) => item.trim())
    .filter((id) => DEFAULT_FAVORITE_ORDER.includes(id) || id.startsWith(PIN_TOKEN_PREFIX))
    .filter((id, index, list) => list.indexOf(id) === index);
  for (const id of DEFAULT_FAVORITE_ORDER) {
    if (!parsed.includes(id)) parsed.push(id);
  }
  return parsed;
}

export function serializeFavoriteOrder(order: string[]): string {
  return order.join(",");
}

/** 把保存的顺序与当前固定目录对齐：保留已有顺序，移除失效 pin，末尾补齐缺失项。 */
export function mergeFavoriteOrder(order: string[], pins: string[]): string[] {
  const pinSet = new Set(pins);
  const out: string[] = [];
  for (const id of order) {
    if (isPinToken(id)) {
      if (pinSet.has(pinPathFromToken(id)) && !out.includes(id)) out.push(id);
    } else if (DEFAULT_FAVORITE_ORDER.includes(id) && !out.includes(id)) {
      out.push(id);
    }
  }
  for (const id of DEFAULT_FAVORITE_ORDER) {
    if (!out.includes(id)) out.push(id);
  }
  for (const path of pins) {
    const token = pinToken(path);
    if (!out.includes(token)) out.push(token);
  }
  return out;
}

/** 在合并列表中把 source 移到 target 之前或之后；无效位置返回原数组。 */
export function moveFavoriteToken(order: string[], source: string, target: string, after: boolean): string[] {
  if (source === target || !order.includes(source) || !order.includes(target)) return order;
  const next = order.filter((id) => id !== source);
  const index = next.indexOf(target);
  if (index < 0) return order;
  next.splice(after ? index + 1 : index, 0, source);
  return next;
}

/** 把 token 插入到 target 之前/之后（target 为空时追加到末尾），并去掉原位置。 */
export function insertFavoriteToken(order: string[], token: string, target?: string | null, after = true): string[] {
  const next = order.filter((id) => id !== token);
  const index = target ? next.indexOf(target) : -1;
  if (index < 0) next.push(token);
  else next.splice(after ? index + 1 : index, 0, token);
  return next;
}

/** 把一组 token 按给定顺序插入到 target 之前/之后（target 为空时追加到末尾）。 */
export function insertFavoriteTokens(
  order: string[],
  tokens: string[],
  target?: string | null,
  after = true,
): string[] {
  let next = order;
  if (!target) {
    for (const token of tokens) next = insertFavoriteToken(next, token);
    return next;
  }
  const pending = tokens.filter((token) => token !== target);
  if (after) {
    for (const token of [...pending].reverse()) next = insertFavoriteToken(next, token, target, true);
  } else {
    for (const token of pending) next = insertFavoriteToken(next, token, target, false);
  }
  return next;
}

/** 文件列表拖动文件夹时写入的 dataTransfer 数据。 */
export function setPathDragData(transfer: DataTransfer | null | undefined, path: string): void {
  if (!transfer) return;
  transfer.setData(FAVORITE_PATH_MIME, path);
  transfer.setData("text/plain", path);
  transfer.effectAllowed = "copy";
}

// ---- 侧栏条目可见性（sidebar_show_* 键，默认全部显示） ----

export type SidebarVisibilityItem = { id: string; settingKey: string; labelKey: string };

export const SIDEBAR_VISIBILITY_ITEMS: SidebarVisibilityItem[] = [
  { id: "trash", settingKey: "sidebar_show_trash", labelKey: "sidebar.trash" },
  { id: "home", settingKey: "sidebar_show_username", labelKey: "sidebar.home" },
  { id: "applications", settingKey: "sidebar_show_applications", labelKey: "sidebar.applications" },
  { id: "desktop", settingKey: "sidebar_show_desktop", labelKey: "sidebar.desktop" },
  { id: "documents", settingKey: "sidebar_show_documents", labelKey: "sidebar.documents" },
  { id: "downloads", settingKey: "sidebar_show_downloads", labelKey: "sidebar.downloads" },
  { id: "pictures", settingKey: "sidebar_show_pictures", labelKey: "sidebar.pictures" },
  { id: "music", settingKey: "sidebar_show_music", labelKey: "sidebar.music" },
  { id: "movies", settingKey: "sidebar_show_movies", labelKey: "sidebar.movies" },
  { id: "volume:/", settingKey: "sidebar_show_macintosh_hd", labelKey: "sidebar.rootVolume" },
];

/** 按 sidebar_show_* 设置过滤侧栏快照：键值为 false 的条目隐藏。 */
export function filterSidebarSnapshot<T extends { sections: { items: { id: string }[] }[] }>(
  snapshot: T,
  hidden: Record<string, boolean>,
): T {
  if (Object.keys(hidden).length === 0) return snapshot;
  return {
    ...snapshot,
    sections: snapshot.sections.map((section) => ({
      ...section,
      items: section.items.filter((item) => !hidden[item.id]),
    })),
  } as T;
}

// ---- 自定义侧栏分组（设置键 sidebar_groups_v1） ----

export const SIDEBAR_GROUPS_KEY = "sidebar_groups_v1";

export type SidebarGroup = {
  id: string;
  name: string;
  paths: string[];
};

export const MAX_GROUP_NAME = 80;

export function parseSidebarGroups(raw: string | null): SidebarGroup[] {
  if (!raw || !raw.trim()) return [];
  try {
    const parsed = JSON.parse(raw) as unknown;
    if (!Array.isArray(parsed)) return [];
    const groups: SidebarGroup[] = [];
    const ids = new Set<string>();
    for (const item of parsed) {
      if (!item || typeof item !== "object") continue;
      const value = item as Record<string, unknown>;
      const id = typeof value.id === "string" ? value.id.trim() : "";
      const name = typeof value.name === "string" ? value.name.trim().slice(0, MAX_GROUP_NAME) : "";
      if (!id || !name || ids.has(id)) continue;
      ids.add(id);
      const paths = Array.isArray(value.paths)
        ? value.paths.filter((p): p is string => typeof p === "string" && p.startsWith("/"))
        : [];
      groups.push({ id, name, paths: [...new Set(paths)] });
    }
    return groups;
  } catch {
    return [];
  }
}

export function serializeSidebarGroups(groups: SidebarGroup[]): string {
  return JSON.stringify(groups);
}

export type GroupMutation = { groups: SidebarGroup[]; error?: "invalid" | "duplicate" | "not_found"; group?: SidebarGroup };

function validateGroupName(groups: SidebarGroup[], name: string, excludeId?: string): "invalid" | "duplicate" | null {
  const trimmed = name.trim();
  if (!trimmed || trimmed.length > MAX_GROUP_NAME) return "invalid";
  const lower = trimmed.toLowerCase();
  if (groups.some((group) => group.id !== excludeId && group.name.toLowerCase() === lower)) return "duplicate";
  return null;
}

export function addSidebarGroup(groups: SidebarGroup[], name: string, id?: string): GroupMutation {
  const error = validateGroupName(groups, name);
  if (error) return { groups, error };
  const trimmed = name.trim();
  let nextId = id?.trim() || "";
  if (!nextId) {
    nextId = `g-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
  }
  while (groups.some((group) => group.id === nextId)) nextId = `${nextId}x`;
  const group: SidebarGroup = { id: nextId, name: trimmed, paths: [] };
  return { groups: [...groups, group], group };
}

export function renameSidebarGroup(groups: SidebarGroup[], id: string, name: string): GroupMutation {
  if (!groups.some((group) => group.id === id)) return { groups, error: "not_found" };
  const error = validateGroupName(groups, name, id);
  if (error) return { groups, error };
  const trimmed = name.trim();
  return { groups: groups.map((group) => (group.id === id ? { ...group, name: trimmed } : group)) };
}

export function deleteSidebarGroup(groups: SidebarGroup[], id: string): GroupMutation {
  if (!groups.some((group) => group.id === id)) return { groups, error: "not_found" };
  return { groups: groups.filter((group) => group.id !== id) };
}

export function addGroupPaths(groups: SidebarGroup[], id: string, paths: string[]): GroupMutation {
  if (!groups.some((group) => group.id === id)) return { groups, error: "not_found" };
  const valid = paths.filter((path) => path.startsWith("/"));
  if (valid.length === 0) return { groups };
  return {
    groups: groups.map((group) =>
      group.id === id ? { ...group, paths: [...new Set([...group.paths, ...valid])] } : group,
    ),
  };
}

export function removeGroupPath(groups: SidebarGroup[], id: string, path: string): GroupMutation {
  if (!groups.some((group) => group.id === id)) return { groups, error: "not_found" };
  return {
    groups: groups.map((group) =>
      group.id === id ? { ...group, paths: group.paths.filter((item) => item !== path) } : group,
    ),
  };
}
