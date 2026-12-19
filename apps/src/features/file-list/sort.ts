// 排序、分组与过滤规则。
import type { FileEntry } from "../../lib/ipc";

export type SortField = "name" | "modified" | "size" | "type";
export type SortPriority = "files" | "folders" | "none";
export type GroupField = "none" | "type" | "modified" | "size";

export type SortSettings = {
  sortField: SortField;
  sortAscending: boolean;
  sortPriority: SortPriority;
  groupField: GroupField;
};

export type HideSettings = {
  hideSystemFiles: boolean;
  hideDotFiles: boolean;
  hideDotFolders: boolean;
};

/** 默认排序：名称升序、文件夹优先、按种类分组。 */
export const DEFAULT_SORT: SortSettings = {
  sortField: "name",
  sortAscending: true,
  sortPriority: "folders",
  groupField: "type",
};

export const DEFAULT_HIDE: HideSettings = {
  hideSystemFiles: true,
  hideDotFiles: true,
  hideDotFolders: true,
};

// 枚举值顺序，用于读写数字枚举与字符串。
const SORT_FIELDS: SortField[] = ["name", "modified", "size", "type"];
const SORT_PRIORITIES: SortPriority[] = ["files", "folders", "none"];
const GROUP_FIELDS: GroupField[] = ["none", "type", "modified", "size"];

function pickEnum<T extends string>(value: unknown, values: T[]): T | undefined {
  if (typeof value === "number" && values[value]) return values[value];
  if (typeof value === "string") {
    const lowered = value.toLowerCase();
    return values.find((item) => item === lowered);
  }
  return undefined;
}

export function parseSortField(value: unknown): SortField | undefined {
  return pickEnum(value, SORT_FIELDS);
}

export function parseSortPriority(value: unknown): SortPriority | undefined {
  return pickEnum(value, SORT_PRIORITIES);
}

export function parseGroupField(value: unknown): GroupField | undefined {
  return pickEnum(value, GROUP_FIELDS);
}

export function parseBool(value: unknown, fallback: boolean): boolean {
  if (typeof value === "boolean") return value;
  if (typeof value === "string") {
    const lowered = value.toLowerCase();
    if (lowered === "true" || lowered === "1") return true;
    if (lowered === "false" || lowered === "0") return false;
  }
  if (typeof value === "number") return value !== 0;
  return fallback;
}

/** 从 app_settings 的原始字符串读取全局排序与过滤默认值。 */
export function parseGlobalSettings(read: (key: string) => string | null | undefined): {
  sort: SortSettings;
  hide: HideSettings;
} {
  return {
    sort: {
      sortField: parseSortField(read("SortField")) ?? DEFAULT_SORT.sortField,
      sortAscending: parseBool(read("SortAscending"), DEFAULT_SORT.sortAscending),
      sortPriority: parseSortPriority(read("SortPriority")) ?? DEFAULT_SORT.sortPriority,
      groupField: parseGroupField(read("GroupField")) ?? DEFAULT_SORT.groupField,
    },
    hide: {
      hideSystemFiles: parseBool(read("HideSystemFiles"), true),
      hideDotFiles: parseBool(read("HideDotFiles"), true),
      hideDotFolders: parseBool(read("HideDotFolders"), true),
    },
  };
}

const SYSTEM_FILE_NAMES = new Set([
  ".ds_store",
  "thumbs.db",
  "desktop.ini",
  ".spotlight-v100",
  ".trashes",
  ".fseventsd",
  ".localized",
]);

function isFolder(entry: FileEntry): boolean {
  return entry.kind === "directory";
}

/** ⌘⇧. 切换点文件与点文件夹：两者始终一起显示或一起隐藏。 */
export function toggleDotVisibility(hide: HideSettings): HideSettings {
  const hidden = hide.hideDotFiles || hide.hideDotFolders;
  return { ...hide, hideDotFiles: !hidden, hideDotFolders: !hidden };
}

/** 按隐藏设置过滤条目。 */
export function filterEntries(entries: FileEntry[], hide: HideSettings): FileEntry[] {
  return entries.filter((entry) => {
    const name = entry.name;
    const lower = name.toLowerCase();
    if (lower.endsWith(".fkfinder-tmp")) return false;
    if (hide.hideSystemFiles && SYSTEM_FILE_NAMES.has(lower)) return false;
    if (hide.hideDotFiles && !isFolder(entry) && name.startsWith(".")) return false;
    if (hide.hideDotFolders && isFolder(entry) && name.startsWith(".")) return false;
    return true;
  });
}

function extensionOf(entry: FileEntry): string {
  if (isFolder(entry)) return "";
  const index = entry.name.lastIndexOf(".");
  return index > 0 ? entry.name.slice(index).toLowerCase() : "";
}

/** 不区分大小写的序数比较，对应 .NET 的 OrdinalIgnoreCase。 */
function compareCI(a: string, b: string): number {
  const left = a.toLowerCase();
  const right = b.toLowerCase();
  return left < right ? -1 : left > right ? 1 : 0;
}

/**
 * 比较规则：文件夹/文件优先不受升降序影响；
 * 种类相同时名称始终升序；其余排序按升降序反转。
 */
export function entriesComparer(settings: SortSettings): (left: FileEntry, right: FileEntry) => number {
  const { sortField, sortAscending, sortPriority } = settings;
  const ordered = (result: number) => (sortAscending ? result : -result);
  return (left, right) => {
    const leftDir = isFolder(left);
    const rightDir = isFolder(right);
    if (sortPriority === "files" && leftDir !== rightDir) return leftDir ? 1 : -1;
    if (sortPriority === "folders" && leftDir !== rightDir) return leftDir ? -1 : 1;

    switch (sortField) {
      case "modified":
        return ordered((left.modifiedMs ?? 0) - (right.modifiedMs ?? 0));
      case "size":
        return ordered(left.size - right.size);
      case "type": {
        const byExt = ordered(compareCI(extensionOf(left), extensionOf(right)));
        if (byExt !== 0) return byExt;
        return compareCI(left.name, right.name);
      }
      default:
        return ordered(compareCI(left.name, right.name));
    }
  };
}

export function sortEntries(entries: FileEntry[], settings: SortSettings): FileEntry[] {
  return [...entries].sort(entriesComparer(settings));
}

/** 两个已按同一比较器排序的列表做 O(n) 稳定合并，左侧先到者胜出。 */
export function mergeSortedEntries(
  left: FileEntry[],
  right: FileEntry[],
  compare: (left: FileEntry, right: FileEntry) => number,
): FileEntry[] {
  if (left.length === 0) return right;
  if (right.length === 0) return left;
  const merged = new Array<FileEntry>(left.length + right.length);
  let i = 0;
  let j = 0;
  let k = 0;
  while (i < left.length && j < right.length) {
    if (compare(left[i]!, right[j]!) <= 0) merged[k++] = left[i++]!;
    else merged[k++] = right[j++]!;
  }
  while (i < left.length) merged[k++] = left[i++]!;
  while (j < right.length) merged[k++] = right[j++]!;
  return merged;
}

// ---- 分组 ----

export type EntryGroup = { key: string; entries: FileEntry[] };

const IMAGE_EXT = new Set([".jpg", ".jpeg", ".png", ".gif", ".bmp", ".tiff", ".svg", ".webp", ".heic"]);
const MOVIE_EXT = new Set([".mp4", ".mov", ".avi", ".mkv", ".wmv", ".flv"]);
const AUDIO_EXT = new Set([".mp3", ".wav", ".flac", ".aac", ".m4a", ".wma"]);
const DOC_EXT = new Set([".doc", ".docx", ".txt", ".rtf", ".odt", ".pages"]);
const SHEET_EXT = new Set([".xls", ".xlsx", ".csv", ".numbers"]);
const ARCHIVE_EXT = new Set([".zip", ".rar", ".7z", ".tar", ".gz", ".bz2", ".xz", ".zst", ".tgz", ".tbz", ".tbz2", ".txz", ".tzst"]);
const DISK_IMAGE_EXT = new Set([".dmg", ".iso", ".img", ".sparseimage", ".toast", ".vhd", ".vhdx", ".vmdk", ".qcow2"]);
const INSTALLER_EXT = new Set([".pkg", ".mpkg", ".msi", ".deb", ".rpm", ".apk", ".ipa"]);
const SOURCE_EXT = new Set([".cs", ".js", ".ts", ".py", ".java", ".cpp", ".h", ".go", ".rs", ".swift", ".kt"]);
const DEV_EXT = new Set([".html", ".css", ".json", ".xml", ".yaml", ".yml", ".toml", ".md"]);

function isApp(entry: FileEntry): boolean {
  return isFolder(entry) && entry.name.toLowerCase().endsWith(".app");
}

function isSystemApp(entry: FileEntry): boolean {
  return isApp(entry) && entry.path.startsWith("/System/");
}

function typeGroupKey(entry: FileEntry): string {
  if (isApp(entry)) return isSystemApp(entry) ? "system_apps" : "user_apps";
  if (isFolder(entry)) return "folder";
  const ext = extensionOf(entry);
  if (IMAGE_EXT.has(ext)) return "image";
  if (MOVIE_EXT.has(ext)) return "movie";
  if (AUDIO_EXT.has(ext)) return "audio";
  if (ext === ".pdf") return "pdf";
  if (DOC_EXT.has(ext)) return "document";
  if (SHEET_EXT.has(ext)) return "spreadsheet";
  if (ARCHIVE_EXT.has(ext)) return "archive";
  if (DISK_IMAGE_EXT.has(ext)) return "disk_image";
  if (INSTALLER_EXT.has(ext)) return "installer";
  if (SOURCE_EXT.has(ext)) return "source";
  if (DEV_EXT.has(ext)) return "dev";
  return "other";
}

const DATE_GROUPS = ["future", "today", "yesterday", "week", "month", "three_months", "this_year", "earlier"] as const;
const SIZE_GROUPS = [">1gb", "100mb-1gb", "1-100mb", "<1mb", "<1kb", "empty", "app"] as const;

function dateGroupKey(entry: FileEntry, today: Date): string {
  const ms = entry.modifiedMs;
  if (ms == null) return "earlier";
  const date = new Date(ms);
  const localDate = new Date(date.getFullYear(), date.getMonth(), date.getDate());
  const days = Math.round((today.getTime() - localDate.getTime()) / 86400000);
  if (days < 0) return "future";
  if (days === 0) return "today";
  if (days === 1) return "yesterday";
  if (days < 7) return "week";
  if (days < 30) return "month";
  const threeMonthsAgo = new Date(today.getFullYear(), today.getMonth() - 3, today.getDate());
  if (localDate >= threeMonthsAgo) return "three_months";
  if (localDate.getFullYear() === today.getFullYear()) return "this_year";
  return "earlier";
}

function sizeGroupKey(entry: FileEntry): string {
  if (isApp(entry)) return "app";
  if (isFolder(entry)) return "folder";
  const size = entry.size;
  if (size === 0) return "empty";
  if (size < 1024) return "<1kb";
  if (size < 1024 * 1024) return "<1mb";
  if (size < 100 * 1024 * 1024) return "1-100mb";
  if (size < 1024 * 1024 * 1024) return "100mb-1gb";
  return ">1gb";
}

function groupKey(entry: FileEntry, field: GroupField, today: Date): string {
  switch (field) {
    case "type":
      return typeGroupKey(entry);
    case "modified":
      return dateGroupKey(entry, today);
    case "size":
      return sizeGroupKey(entry);
    default:
      return "";
  }
}

/** 分组顺序受「文件夹/文件优先」影响。 */
function groupRank(key: string, field: GroupField, priority: SortPriority): number {
  if (field === "type") {
    if (priority === "folders") {
      return key === "folder" ? 0 : key === "system_apps" ? 1 : key === "user_apps" ? 2 : 3;
    }
    if (priority === "files") {
      return key === "folder" ? 3 : key === "system_apps" ? 0 : key === "user_apps" ? 1 : 2;
    }
    return 0;
  }
  if (field === "modified") return DATE_GROUPS.indexOf(key as (typeof DATE_GROUPS)[number]);
  if (field === "size") {
    if (key === "folder") return priority === "folders" ? -1 : SIZE_GROUPS.length;
    return SIZE_GROUPS.indexOf(key as (typeof SIZE_GROUPS)[number]);
  }
  return 0;
}

/** 分组只依赖已经排好序的条目，组内顺序与组间顺序保持一致。 */
export function groupEntries(sorted: FileEntry[], settings: SortSettings, now = new Date()): EntryGroup[] {
  if (settings.groupField === "none") return [{ key: "", entries: sorted }];
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const map = new Map<string, EntryGroup>();
  const order: string[] = [];
  for (const entry of sorted) {
    const key = groupKey(entry, settings.groupField, today);
    let group = map.get(key);
    if (!group) {
      group = { key, entries: [] };
      map.set(key, group);
      order.push(key);
    }
    group.entries.push(entry);
  }
  // 稳定排序：同 rank 的组保持首次出现（即首条目排序）顺序。
  return order
    .map((key, index) => ({ key, index, rank: groupRank(key, settings.groupField, settings.sortPriority) }))
    .sort((a, b) => a.rank - b.rank || a.index - b.index)
    .map(({ key }) => map.get(key)!);
}

const GROUP_LABEL_KEYS: Record<string, string> = {
  folder: "ui.020",
  system_apps: "group.system_apps",
  user_apps: "group.user_apps",
  image: "ui.392",
  movie: "ui.393",
  audio: "ui.394",
  pdf: "ui.395",
  document: "ui.396",
  spreadsheet: "ui.397",
  archive: "ui.398",
  disk_image: "disk.image",
  installer: "group.installer",
  source: "ui.399",
  dev: "ui.400",
  other: "ui.401",
  future: "ui.378",
  today: "ui.379",
  yesterday: "ui.380",
  week: "ui.381",
  month: "ui.382",
  three_months: "ui.383",
  this_year: "ui.384",
  earlier: "ui.385",
  ">1gb": "ui.386",
  "100mb-1gb": "ui.387",
  "1-100mb": "ui.388",
  "<1mb": "ui.389",
  "<1kb": "ui.390",
  empty: "ui.391",
  app: "ui.172",
};

export function groupLabelKey(key: string): string {
  return GROUP_LABEL_KEYS[key] ?? key;
}

// ---- 分组头折叠 ----

export type CollapsedGroups = Record<string, boolean>;

export function toggleGroupCollapsed(collapsed: CollapsedGroups, groupKey: string): CollapsedGroups {
  return { ...collapsed, [groupKey]: !collapsed[groupKey] };
}

/** 当前列表所属目录：取首个条目的父目录，折叠状态按目录隔离。 */
export function groupScope(groups: EntryGroup[]): string {
  for (const group of groups) {
    const first = group.entries[0];
    if (!first) continue;
    const index = first.path.lastIndexOf("/");
    return index <= 0 ? "/" : first.path.slice(0, index);
  }
  return "";
}

// 同一目录的折叠状态在列表、网格、树形视图之间共享；切换视图或窗格内刷新后仍保持。
const collapsedByScope = new Map<string, CollapsedGroups>();
const groupCollapseListeners = new Set<() => void>();

export function collapsedGroupsFor(scope: string): CollapsedGroups {
  return collapsedByScope.get(scope) ?? {};
}

export function toggleGroupCollapsedInScope(scope: string, groupKey: string): void {
  collapsedByScope.set(scope, toggleGroupCollapsed(collapsedGroupsFor(scope), groupKey));
  for (const listener of groupCollapseListeners) listener();
}

export function subscribeGroupCollapsed(listener: () => void): () => void {
  groupCollapseListeners.add(listener);
  return () => {
    groupCollapseListeners.delete(listener);
  };
}

/** 写回 app_settings 时使用枚举名称（如 "Modified"、"Folders"）。 */
export function sortFieldSettingName(field: SortField): string {
  return { name: "Name", modified: "Modified", size: "Size", type: "Type" }[field];
}

export function sortPrioritySettingName(priority: SortPriority): string {
  return { files: "Files", folders: "Folders", none: "None" }[priority];
}

export function groupFieldSettingName(field: GroupField): string {
  return { none: "None", type: "Type", modified: "Modified", size: "Size" }[field];
}
