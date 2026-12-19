// 会话快照与目录偏好的解析/合并。纯函数，便于单测与兼容已有 JSON。
import {
  parseGroupField,
  parseSortField,
  parseSortPriority,
  type GroupField,
  type SortField,
  type SortPriority,
  type SortSettings,
} from "../features/file-list/sort.ts";
import type { PaneLayout } from "../features/panes/layout.ts";
import { isPaneLayout } from "../features/panes/layout.ts";

export type ViewMode = "grid" | "list" | "columns" | "gallery" | "tree";

// ViewMode 数字枚举顺序：Grid=0, List=1, Column=2, Gallery=3, Tree=4。
const VIEW_MODES: ViewMode[] = ["grid", "list", "columns", "gallery", "tree"];

export function parseViewMode(value: unknown): ViewMode | undefined {
  if (typeof value === "number" && VIEW_MODES[value]) return VIEW_MODES[value];
  if (typeof value === "string") {
    const lowered = value.toLowerCase();
    if (lowered === "column") return "columns";
    return VIEW_MODES.find((mode) => mode === lowered);
  }
  return undefined;
}

function viewModeToNumber(mode: ViewMode): number {
  return VIEW_MODES.indexOf(mode);
}

/** 写回 app_settings 的全局 ViewMode 时使用枚举名称。 */
export function viewModeSettingName(mode: ViewMode): string {
  return { grid: "Grid", list: "List", columns: "Column", gallery: "Gallery", tree: "Tree" }[mode];
}

export type SessionSnapshot = {
  path: string;
  history: { entries: string[]; index: number };
  recent: string[];
  viewMode: ViewMode;
  layout?: PaneLayout;
  panes?: string[];
  activePane?: number;
  sort?: SortSettings;
};

export const SESSION_KEY = "session_state";

/** 默认视图是网格。 */
export function parseSession(raw: string | null | undefined, fallbackPath = "/Users"): SessionSnapshot {
  const fallback: SessionSnapshot = {
    path: fallbackPath,
    history: { entries: [], index: -1 },
    recent: [],
    viewMode: "grid",
  };
  if (!raw) return fallback;
  try {
    const data = JSON.parse(raw) as Partial<SessionSnapshot>;
    const path = typeof data.path === "string" && data.path.startsWith("/") ? data.path : fallback.path;
    const entries = Array.isArray(data.history?.entries)
      ? data.history.entries.filter((entry): entry is string => typeof entry === "string")
      : [];
    const rawIndex = data.history?.index;
    const index =
      typeof rawIndex === "number" && rawIndex >= 0 && rawIndex < entries.length ? rawIndex : entries.length - 1;
    const recent = Array.isArray(data.recent)
      ? data.recent.filter((entry): entry is string => typeof entry === "string")
      : [];
    const session: SessionSnapshot = {
      path,
      history: { entries, index },
      recent,
      viewMode: parseViewMode(data.viewMode) ?? "grid",
    };
    if (isPaneLayout(data.layout)) session.layout = data.layout;
    const rawData = data as Record<string, unknown>;
    const rawSort =
      rawData.sort && typeof rawData.sort === "object"
        ? (rawData.sort as Record<string, unknown>)
        : rawData;
    const sortField = parseSortField(rawSort.sortField);
    const sortAscending = typeof rawSort.sortAscending === "boolean" ? rawSort.sortAscending : undefined;
    const sortPriority = parseSortPriority(rawSort.sortPriority);
    const groupField = parseGroupField(rawSort.groupField);
    if (sortField && sortAscending !== undefined && sortPriority && groupField) {
      session.sort = { sortField, sortAscending, sortPriority, groupField };
    }
    const rawPanes = data.panes;
    if (
      Array.isArray(rawPanes) &&
      rawPanes.length > 0 &&
      rawPanes.every((entry): entry is string => typeof entry === "string" && entry.startsWith("/"))
    ) {
      session.panes = [...rawPanes];
      const rawActive = data.activePane;
      if (
        typeof rawActive === "number" &&
        Number.isInteger(rawActive) &&
        rawActive >= 0 &&
        rawActive < rawPanes.length
      ) {
        session.activePane = rawActive;
      }
    }
    return session;
  } catch {
    return fallback;
  }
}

export function serializeSession(session: SessionSnapshot): string {
  return JSON.stringify(session);
}

export type DirectoryPrefs = {
  viewMode?: ViewMode;
  sortField?: SortField;
  sortAscending?: boolean;
  sortPriority?: SortPriority;
  groupField?: GroupField;
  infoPanel?: boolean;
  previewPane?: boolean;
};

/** 解析目录偏好；兼容 PascalCase 字段与数字枚举，其余字段忽略但合并时原样保留。 */
export function parseDirectoryPrefs(raw: string | null | undefined): DirectoryPrefs {
  if (!raw) return {};
  try {
    const data = JSON.parse(raw) as Record<string, unknown>;
    const prefs: DirectoryPrefs = {};
    const mode = parseViewMode(data.ViewMode ?? data.viewMode);
    if (mode) prefs.viewMode = mode;
    const sortField = parseSortField(data.Sort ?? data.sortField ?? data.sort);
    if (sortField) prefs.sortField = sortField;
    const ascending = data.Ascending ?? data.sortAscending ?? data.ascending;
    if (typeof ascending === "boolean") prefs.sortAscending = ascending;
    const priority = parseSortPriority(data.Priority ?? data.sortPriority ?? data.priority);
    if (priority) prefs.sortPriority = priority;
    const group = parseGroupField(data.GroupField ?? data.groupField);
    if (group) prefs.groupField = group;
    const infoPanel = data.InfoPanel ?? data.infoPanel;
    if (typeof infoPanel === "boolean") prefs.infoPanel = infoPanel;
    const previewPane = data.PreviewPane ?? data.previewPane;
    if (typeof previewPane === "boolean") prefs.previewPane = previewPane;
    return prefs;
  } catch {
    return {};
  }
}

/** 合并目录偏好并保留未知字段，统一用 PascalCase 字段名与数字枚举写回。 */
export function mergeDirectoryPrefs(raw: string | null | undefined, patch: DirectoryPrefs): string {
  let base: Record<string, unknown> = {};
  if (raw) {
    try {
      const parsed: unknown = JSON.parse(raw);
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) base = parsed as Record<string, unknown>;
    } catch {
      base = {};
    }
  }
  if (patch.viewMode !== undefined) {
    base.ViewMode = viewModeToNumber(patch.viewMode);
    delete base.viewMode;
  }
  if (patch.sortField !== undefined) {
    base.Sort = ["name", "modified", "size", "type"].indexOf(patch.sortField);
    delete base.sortField;
    delete base.sort;
  }
  if (patch.sortAscending !== undefined) {
    base.Ascending = patch.sortAscending;
    delete base.sortAscending;
    delete base.ascending;
  }
  if (patch.sortPriority !== undefined) {
    base.Priority = ["files", "folders", "none"].indexOf(patch.sortPriority);
    delete base.sortPriority;
    delete base.priority;
  }
  if (patch.groupField !== undefined) {
    base.GroupField = ["none", "type", "modified", "size"].indexOf(patch.groupField);
    delete base.groupField;
  }
  if (patch.infoPanel !== undefined) {
    base.InfoPanel = patch.infoPanel;
    delete base.infoPanel;
  }
  if (patch.previewPane !== undefined) {
    base.PreviewPane = patch.previewPane;
    delete base.previewPane;
  }
  return JSON.stringify(base);
}
