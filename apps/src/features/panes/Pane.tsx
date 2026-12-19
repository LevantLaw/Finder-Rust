import { createEffect, createMemo, createSignal, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import { prefetchNativeFolderIcons } from "../../components/icon/folder-icon-cache";
import {
  airdropSend,
  airdropSupported,
  applicationsForPath,
  appIconSrc,
  cancelRequest,
  chooseApplication,
  chooseFolder,
  copyFilePromises,
  createFile,
  createFolder,
  createTag,
  deletePermanent,
  diskList,
  enqueueTaskWithConflicts,
  findConflicts,
  emptyTrash as requestEmptyTrash,
  errorText,
  getDirectoryPreferences,
  listDir,
  listInstalledApps,
  onDirectoryChanged,
  listOpenWithApps,
  listTags,
  localsendConnect,
  localsendSend,
  localsendStatus,
  networkListMounts,
  openEntries,
  openInTerminal,
  openWithApp,
  putBackFromTrash,
  quicklookOpen,
  renameEntry,
  revealInFinder,
  saveDirectoryPreferences,
  setFileTags,
  startTask,
  streamDir,
  tagsFor,
  taskSnapshot,
  undoLastOperation,
  unwatchDirectory,
  watchDirectory,
  type AppCandidate,
  type ConflictAction,
  type DiskInfo,
  type FileEntry,
  type InstalledApp,
  type MountInfo,
  type OpenWithApp,
  type SidebarSnapshot,
  type Tag,
  type TaskConflictOverride,
  type TaskKind,
  type TaskSnapshot,
} from "../../lib/ipc";
import { clipboard, setClipboard } from "../../lib/clipboard";
import {
  mergeDirectoryPrefs,
  parseDirectoryPrefs,
  type ViewMode,
} from "../../lib/session";
import { formatSize } from "../file-list/format";
import { formatDriveSize, matchRoot, summarizeSelection } from "./status";
import { moveSelectionIndex, selectionRange } from "./selection";
import { adjustViewScaleIndex, DEFAULT_VIEW_SCALE_INDEX, viewScaleAt } from "./view-scale";
import { FileList } from "../file-list/FileList";
import { ContextMenu, type ContextMenuItem } from "../../components/context-menu/ContextMenu";
import { BatchRenameDialog } from "../../components/dialogs/BatchRenameDialog";
import { ConfirmDialog } from "../../components/dialogs/ConfirmDialog";
import { ConflictDialog } from "../../components/dialogs/ConflictDialog";
import { PromptDialog } from "../../components/dialogs/PromptDialog";
import { IconGrid } from "../file-list/IconGrid";
import {
  entriesComparer,
  filterEntries,
  groupEntries,
  mergeSortedEntries,
  sortEntries,
  type HideSettings,
  type SortField,
  type SortSettings,
} from "../file-list/sort";
import { TreeView } from "../views/TreeView";
import { ColumnsView } from "../views/ColumnsView";
import { GalleryView } from "../views/GalleryView";
import { HomeView, HOME_PATH } from "../home/HomeView";
import { InfoPanel } from "../info-panel/InfoPanel";
import { PreviewPanel } from "../preview/PreviewPanel";
import { Toolbar } from "../toolbar/Toolbar";
import {
  canGoBack,
  canGoForward,
  currentEntry,
  EMPTY_HISTORY,
  goBack,
  goForward,
  pushHistory,
  type History,
} from "../toolbar/navigation";
import { normalizePath, parentPath, realPath } from "../toolbar/path";
import { APPLICATIONS_PATH, listApplications } from "./applications";
import { entryDisplayName, selectionSubject, TRASH_PATH } from "../trash/trash";
import type { BehaviorPatch, DefaultsPatch } from "../settings/SettingsView";
import { t } from "../../i18n";
import { isTerminalTask } from "../tasks/task-model";

const BUILTIN_REVEAL_IN_FINDER = "fkfinder.builtin.reveal-in-finder";
const BUILTIN_OPEN_IN_TERMINAL = "fkfinder.builtin.open-in-terminal";

const isBuiltinOpenWith = (bundleId: string) =>
  bundleId === BUILTIN_REVEAL_IN_FINDER || bundleId === BUILTIN_OPEN_IN_TERMINAL;

const isAppBundle = (entry: FileEntry) =>
  entry.kind === "directory" && (entry.icon.variant === "appIcon" || entry.name.toLowerCase().endsWith(".app"));

const folderBaseName = (target: string) => target.split("/").filter(Boolean).pop() ?? target;

const canMoveTo = (targets: string[], destination: string): boolean => {
  const dest = destination.replace(/\/+$/, "") || "/";
  return targets.every((target) => {
    const normalized = target.replace(/\/+$/, "") || "/";
    const parent = normalized.split("/").slice(0, -1).join("/") || "/";
    return dest !== parent && dest !== normalized && !dest.startsWith(`${normalized}/`);
  });
};

type NewFileDefinition = {
  extension: string;
  labelKey: string;
  nameKey: string;
  bundleIds: string[];
};

const NEW_FILE_APPS: NewFileDefinition[] = [
  { extension: ".docx", labelKey: "menu.new.word", nameKey: "menu.new.document", bundleIds: ["com.microsoft.Word", "com.kingsoft.wpsoffice.mac"] },
  { extension: ".xlsx", labelKey: "menu.new.excel", nameKey: "menu.new.sheet", bundleIds: ["com.microsoft.Excel", "com.kingsoft.wpsoffice.mac"] },
  { extension: ".pptx", labelKey: "menu.new.powerpoint", nameKey: "menu.new.slides", bundleIds: ["com.microsoft.Powerpoint", "com.kingsoft.wpsoffice.mac"] },
  { extension: ".pages", labelKey: "menu.new.pages", nameKey: "menu.new.document", bundleIds: ["com.apple.iWork.Pages"] },
  { extension: ".numbers", labelKey: "menu.new.numbers", nameKey: "menu.new.sheet", bundleIds: ["com.apple.iWork.Numbers"] },
  { extension: ".key", labelKey: "menu.new.keynote", nameKey: "menu.new.slides", bundleIds: ["com.apple.iWork.Keynote"] },
];

const KEY_DISPLAY: Record<string, string> = {
  backspace: "⌫",
  delete: "⌦",
  del: "⌦",
  enter: "↩",
  return: "↩",
  space: "空格",
  tab: "Tab",
  esc: "Esc",
  escape: "Esc",
  arrowup: "↑",
  arrowdown: "↓",
  arrowleft: "←",
  arrowright: "→",
  up: "↑",
  down: "↓",
  left: "←",
  right: "→",
  "[": "[",
  "]": "]",
  ",": ",",
  ".": ".",
  "-": "−",
  "=": "=",
  "/": "/",
  ";": ";",
  "'": "'",
  "\\": "\\",
  "`": "`",
};

/** 把设置里的 `cmd+shift+c` 转成菜单显示格式 `⇧⌘C`。 */
function formatShortcut(binding: string | undefined, fallback = ""): string {
  if (!binding) return fallback;
  const parts = binding
    .split("+")
    .map((part) => part.trim())
    .filter(Boolean);
  let control = false;
  let alt = false;
  let shift = false;
  let meta = false;
  let key = "";
  for (const part of parts) {
    const lower = part.toLowerCase();
    if (lower === "ctrl" || lower === "control") control = true;
    else if (lower === "alt" || lower === "option" || lower === "opt") alt = true;
    else if (lower === "shift") shift = true;
    else if (lower === "cmd" || lower === "command" || lower === "meta" || lower === "super") meta = true;
    else key = part;
  }
  const displayKey = KEY_DISPLAY[key.toLowerCase()] ?? (/^[a-z]$/i.test(key) ? key.toUpperCase() : key);
  return `${control ? "Control + " : ""}${alt ? "⌥" : ""}${shift ? "⇧" : ""}${meta ? "⌘" : ""}${displayKey}`;
}

let installedAppsCache: Promise<InstalledApp[]> | undefined;

function loadInstalledApps(): Promise<InstalledApp[]> {
  if (!installedAppsCache) {
    installedAppsCache = listInstalledApps().catch((err) => {
      installedAppsCache = undefined;
      throw err;
    });
  }
  return installedAppsCache;
}

let homeDirPromise: Promise<string> | undefined;

function loadHomeDir(): Promise<string> {
  if (!homeDirPromise) {
    homeDirPromise = import("@tauri-apps/api/path")
      .then(({ homeDir }) => homeDir())
      .then((dir) => normalizePath(dir))
      .catch((err) => {
        homeDirPromise = undefined;
        throw err;
      });
  }
  return homeDirPromise;
}

type PaneDialog =
  | {
      kind: "confirm";
      title: string;
      message: string;
      confirmLabel?: string;
      danger?: boolean;
      onConfirm: () => void;
    }
  | {
      kind: "prompt";
      title: string;
      initialValue?: string;
      confirmLabel?: string;
      onConfirm: (value: string) => void;
    }
  | {
      kind: "conflict";
      sourceName: string;
      destPath: string;
      onChoose: (action: ConflictAction, applyToRemaining: boolean) => void;
      onCancel: () => void;
    }
  | {
      kind: "batchRename";
      entries: FileEntry[];
    };

export type PaneDeps = {
  globalSort: () => SortSettings;
  globalHide: () => HideSettings;
  globalViewMode: () => ViewMode;
  globalPreviewOpen: () => boolean;
  behavior: () => { confirmTrash: boolean; selectAfterPaste: boolean; doubleClickGoUp: boolean };
  recent: () => string[];
  addRecent: (path: string) => void;
  shortcuts: () => Record<string, string>;
  pins: () => string[];
  onTogglePin: (path: string) => void;
  sidebar: () => SidebarSnapshot | undefined;
  onOpenTools: () => void;
  defaultStartPath: () => Promise<string>;
};

/** 一个窗格的全部状态与操作：当前目录、选择、排序与视图都只属于它自己。 */
export function createPaneState(deps: PaneDeps) {
  const [path, setPath] = createSignal("/Users");
  const [entries, setEntries] = createSignal<FileEntry[]>([]);
  const [selectedPaths, setSelectedPaths] = createSignal<string[]>([]);
  const [anchorPath, setAnchorPath] = createSignal<string>();
  const [total, setTotal] = createSignal(0);
  const [loading, setLoading] = createSignal(false);
  const [error, setError] = createSignal<string>();
  const [viewMode, setViewMode] = createSignal<ViewMode>("grid");
  const [viewScaleIndex, setViewScaleIndex] = createSignal(DEFAULT_VIEW_SCALE_INDEX);
  const [sort, setSort] = createSignal<SortSettings>(deps.globalSort());
  const [hide, setHide] = createSignal<HideSettings>(deps.globalHide());
  const [history, setHistory] = createSignal<History>(EMPTY_HISTORY);
  // 预览栏与简介栏默认关闭，只由工具栏按钮手动开关，不随选中或切换目录自动展开。
  const [infoOpen, setInfoOpen] = createSignal(false);
  const [previewOpen, setPreviewOpen] = createSignal(false);
  const [menu, setMenu] = createSignal<{ x: number; y: number; entry?: FileEntry }>();
  const [dialog, setDialog] = createSignal<PaneDialog>();
  const [openWithApps, setOpenWithApps] = createSignal<OpenWithApp[]>([]);
  const [openWithCandidates, setOpenWithCandidates] = createSignal<AppCandidate[]>([]);
  const [allTags, setAllTags] = createSignal<Tag[]>([]);
  const [entryTagIds, setEntryTagIds] = createSignal<string[]>([]);
  const [homePath, setHomePath] = createSignal("");
  const [installedApps, setInstalledApps] = createSignal<InstalledApp[]>([]);
  const [airdropAvailable, setAirdropAvailable] = createSignal(false);
  const [localsendAvailable, setLocalsendAvailable] = createSignal(false);
  const [initialized, setInitialized] = createSignal(false);

  let currentRequestId = "";
  let seq = 0;
  let dirPrefsRaw: string | null = null;
  let restoredSort: SortSettings | undefined;
  let watchedPath: string | undefined;
  let entriesSortKey = "";
  let opening = false;

  const sortKey = (settings: SortSettings) =>
    `${settings.sortField}:${settings.sortAscending}:${settings.sortPriority}:${settings.groupField}`;

  /** 排序设置变化时把已有条目重新排好，流式批次才能继续用 O(n) 合并。 */
  createEffect(() => {
    const current = sort();
    const key = sortKey(current);
    if (key === entriesSortKey) return;
    entriesSortKey = key;
    setEntries((prev) => sortEntries(prev, current));
  });

  function updateWatch(next: string) {
    const target =
      next === HOME_PATH || next === APPLICATIONS_PATH || next === TRASH_PATH ? "" : next;
    if (watchedPath === target) return;
    const previous = watchedPath;
    watchedPath = target || undefined;
    if (previous) void unwatchDirectory(previous).catch(() => undefined);
    if (target) void watchDirectory(target).catch(() => undefined);
  }

  const selected = createMemo<FileEntry | undefined>(() => {
    const paths = selectedPaths();
    const list = entries();
    for (let index = paths.length - 1; index >= 0; index--) {
      const found = list.find((entry) => entry.path === paths[index]);
      if (found) return found;
    }
    return undefined;
  });

  // entries 始终按当前 sort() 有序，这里只做隐藏过滤。
  const visibleEntries = createMemo(() => filterEntries(entries(), hide()));
  const groups = createMemo(() =>
    groupEntries(visibleEntries(), path() === APPLICATIONS_PATH ? { ...sort(), groupField: "type" } : sort()),
  );

  function ensureHomePath() {
    if (homePath()) return;
    const snapshot = deps.sidebar();
    const home = snapshot?.sections
      .flatMap((section) => section.items)
      .find((item) => item.kind === "home" && item.path)?.path;
    if (home) {
      setHomePath(normalizePath(home));
      return;
    }
    void loadHomeDir().then(setHomePath).catch(() => undefined);
  }

  async function open(target: string, record = true) {
    ensureHomePath();
    const normalized =
      target === HOME_PATH ? HOME_PATH : target === TRASH_PATH ? TRASH_PATH : normalizePath(target);
    setSelectedPaths([]);
    setAnchorPath(undefined);
    const pendingSort = restoredSort;
    restoredSort = undefined;
    if (normalized === HOME_PATH) {
      if (currentRequestId) void cancelRequest(currentRequestId);
      currentRequestId = "";
      opening = false;
      setError(undefined);
      setEntries([]);
      setTotal(0);
      setLoading(false);
      setPath(HOME_PATH);
      updateWatch(HOME_PATH);
      if (pendingSort) setSort(pendingSort);
      if (record) {
        setHistory((h) => pushHistory(h, HOME_PATH));
        deps.addRecent(HOME_PATH);
      }
      return;
    }
    if (currentRequestId) void cancelRequest(currentRequestId);
    updateWatch("");
    opening = true;
    const requestId = `list-${++seq}`;
    currentRequestId = requestId;
    setError(undefined);
    setEntries([]);
    setTotal(0);
    setLoading(true);
    const prefsPromise =
      normalized === TRASH_PATH ? Promise.resolve(null) : getDirectoryPreferences(normalized).catch(() => null);
    try {
      if (normalized === APPLICATIONS_PATH) {
        const home = homePath() || (await loadHomeDir().catch(() => ""));
        const applyMerged = (merged: FileEntry[]) => {
          if (requestId !== currentRequestId) return;
          const currentSort = sort();
          entriesSortKey = sortKey(currentSort);
          setEntries(sortEntries(merged, currentSort));
          setTotal(merged.length);
          setLoading(false);
        };
        const merged = await listApplications(listDir, home, applyMerged);
        applyMerged(merged);
      } else {
        await streamDir(normalized, { limit: 256, requestId }, (batch) => {
          if (requestId !== currentRequestId) return;
          const currentSort = sort();
          const key = sortKey(currentSort);
          const sortedBatch = sortEntries(batch.entries, currentSort);
          const compare = entriesComparer(currentSort);
          setEntries((prev) => {
            const base = entriesSortKey === key ? prev : sortEntries(prev, currentSort);
            entriesSortKey = key;
            return mergeSortedEntries(base, sortedBatch, compare);
          });
          setTotal(batch.total);
        });
      }
      const prefsRaw = await prefsPromise;
      if (requestId !== currentRequestId) return;
      dirPrefsRaw = prefsRaw;
      const dirPrefs = parseDirectoryPrefs(prefsRaw);
      const gs = deps.globalSort();
      setViewMode(dirPrefs.viewMode ?? deps.globalViewMode());
      setSort(
        pendingSort ?? {
          sortField: dirPrefs.sortField ?? gs.sortField,
          sortAscending: dirPrefs.sortAscending ?? gs.sortAscending,
          sortPriority: dirPrefs.sortPriority ?? gs.sortPriority,
          groupField: dirPrefs.groupField ?? gs.groupField,
        },
      );
      setHide({ ...deps.globalHide() });

      setPath(normalized);
      updateWatch(normalized);
      if (record) {
        setHistory((h) => pushHistory(h, normalized));
        if (normalized !== TRASH_PATH) deps.addRecent(normalized);
      }
    } catch (e) {
      if (requestId === currentRequestId) {
        setError(errorText(e));
        updateWatch(path());
      }
    } finally {
      if (requestId === currentRequestId) {
        opening = false;
        setLoading(false);
      }
    }
  }

  /** 新窗格第一次出现时才开始加载目录，之后切换布局保留原有状态。 */
  function ensureInitial(target: string) {
    if (initialized()) return;
    setInitialized(true);
    void open(target);
  }

  /** 主窗口恢复会话时把记住的排序设置带入第一次目录加载。 */
  function restoreSort(settings: SortSettings) {
    restoredSort = settings;
    setSort(settings);
  }

  /** 布局从少到多时把新窗格清空并打开默认起始目录。 */
  function resetTo(target: string) {
    setHistory(EMPTY_HISTORY);
    setSelectedPaths([]);
    setAnchorPath(undefined);
    setError(undefined);
    setInfoOpen(false);
    setPreviewOpen(false);
    setMenu(undefined);
    setDialog(undefined);
    setInitialized(true);
    void open(target);
  }

  /** 布局减少窗格时关闭该窗格：取消未完成请求并清空选择与弹层，避免隐藏窗格残留状态。 */
  function close() {
    if (currentRequestId) void cancelRequest(currentRequestId);
    currentRequestId = "";
    setEntries([]);
    setTotal(0);
    setSelectedPaths([]);
    setAnchorPath(undefined);
    setError(undefined);
    setLoading(false);
    setHistory(EMPTY_HISTORY);
    setMenu(undefined);
    setDialog(undefined);
    setInfoOpen(false);
    setPreviewOpen(false);
    setInitialized(false);
    updateWatch("");
  }

  function applyHistory(next: History) {
    const target = currentEntry(next);
    if (!target) return;
    setHistory(next);
    void open(target, false);
  }

  const back = () => applyHistory(goBack(history()));
  const forward = () => applyHistory(goForward(history()));
  const up = () => void open(parentPath(path()));

  function saveDirPrefs(patch: Parameters<typeof mergeDirectoryPrefs>[1]) {
    if (path() === TRASH_PATH) return;
    const json = mergeDirectoryPrefs(dirPrefsRaw, patch);
    dirPrefsRaw = json;
    void saveDirectoryPreferences(path(), json).catch(() => undefined);
  }

  function changeViewMode(mode: ViewMode) {
    setViewMode(mode);
    saveDirPrefs({ viewMode: mode });
  }

  const viewScale = () => viewScaleAt(viewScaleIndex());

  /** 调整视图缩放：只对 grid/list/tree 生效，档位按固定步长线性递增。 */
  function adjustViewScale(direction: number) {
    const mode = viewMode();
    if (mode !== "grid" && mode !== "list" && mode !== "tree") return;
    setViewScaleIndex((index) => adjustViewScaleIndex(index, direction));
  }

  function changeSort(patch: Partial<SortSettings>) {
    setSort((prev) => ({ ...prev, ...patch }));
    saveDirPrefs(patch);
  }

  function toggleInfo() {
    const next = !infoOpen();
    setInfoOpen(next);
    saveDirPrefs({ infoPanel: next });
  }

  function togglePreview() {
    const next = !previewOpen();
    setPreviewOpen(next);
    saveDirPrefs({ previewPane: next });
  }

  function toggleSortField(field: SortField) {
    if (sort().sortField === field) changeSort({ sortAscending: !sort().sortAscending });
    else changeSort({ sortField: field, sortAscending: true });
  }

  function handleDefaultsChange(patch: DefaultsPatch) {
    if (patch.sortField || patch.sortAscending !== undefined || patch.sortPriority || patch.groupField) {
      const gs = deps.globalSort();
      const prefs = parseDirectoryPrefs(dirPrefsRaw);
      setSort({
        sortField: prefs.sortField ?? gs.sortField,
        sortAscending: prefs.sortAscending ?? gs.sortAscending,
        sortPriority: prefs.sortPriority ?? gs.sortPriority,
        groupField: prefs.groupField ?? gs.groupField,
      });
    }
    if (patch.viewMode) {
      if (!parseDirectoryPrefs(dirPrefsRaw).viewMode) setViewMode(patch.viewMode);
    }
    if (patch.hide) {
      setHide({ ...patch.hide });
      // 隐藏掉已选中的点文件，避免键盘操作继续作用于看不见的条目。
      const visible = new Set(filterEntries(entries(), patch.hide).map((entry) => entry.path));
      setSelectedPaths((prev) => (prev.every((item) => visible.has(item)) ? prev : prev.filter((item) => visible.has(item))));
      setAnchorPath((prev) => (prev && visible.has(prev) ? prev : undefined));
    }
  }

  function handleBehaviorChange(patch: BehaviorPatch) {
    // 行为设置由 App 统一保存，窗格在读取时取最新值。
    void patch;
  }

  function resetDirectoryPrefs() {
    dirPrefsRaw = "{}";
    void saveDirectoryPreferences(path(), "{}").catch(() => undefined);
    setViewMode(deps.globalViewMode());
    setSort({ ...deps.globalSort() });
    setHide({ ...deps.globalHide() });
  }

  /** 重新加载当前目录，并尽量保留仍在列表里的选中项。 */
  async function refreshCurrent() {
    const currentPath = path();
    const selected = selectedPaths();
    await open(currentPath, false);
    if (selected.length === 0 || path() !== currentPath) return;
    const available = new Set(entries().map((entry) => entry.path));
    const kept = selected.filter((item) => available.has(item));
    if (kept.length > 0) setSelectedPaths(kept);
  }

  async function waitForTask(id: string): Promise<TaskSnapshot | undefined> {
    for (;;) {
      const snapshot = await taskSnapshot().catch(() => [] as TaskSnapshot[]);
      const task = snapshot.find((item) => item.id === id);
      if (!task) return undefined;
      if (isTerminalTask(task)) return task;
      await new Promise((resolve) => setTimeout(resolve, 150));
    }
  }

  function askConflict(
    source: string,
    destDir: string,
  ): Promise<{ action: ConflictAction; applyToRemaining: boolean } | undefined> {
    return new Promise((resolve) => {
      setDialog({
        kind: "conflict",
        sourceName: source.split("/").pop() ?? source,
        destPath: destDir,
        onChoose: (action, applyToRemaining) => {
          setDialog(undefined);
          resolve({ action, applyToRemaining });
        },
        onCancel: () => {
          setDialog(undefined);
          resolve(undefined);
        },
      });
    });
  }

  /** 入队前先查同名冲突，逐个询问处理方式；取消对话框则放弃整个操作。 */
  async function resolveTaskConflicts(
    sources: string[],
    destDir: string,
  ): Promise<{ action: ConflictAction; overrides: TaskConflictOverride[] } | undefined> {
    const conflicts = await findConflicts(sources, destDir).catch(() => [] as string[]);
    if (conflicts.length === 0) return { action: "keepBoth", overrides: [] };
    const overrides: TaskConflictOverride[] = [];
    let forced: ConflictAction | undefined;
    for (const source of conflicts) {
      let action = forced;
      if (!action) {
        const choice = await askConflict(source, destDir);
        if (!choice) return undefined;
        action = choice.action;
        if (choice.applyToRemaining) forced = action;
      }
      overrides.push({ source, action });
    }
    return { action: forced ?? "keepBoth", overrides };
  }

  async function runTask(kind: TaskKind, sources: string[], destDir: string | null): Promise<TaskSnapshot | undefined> {
    let action: ConflictAction = "keepBoth";
    let overrides: TaskConflictOverride[] = [];
    if (kind !== "trash") {
      const resolved = await resolveTaskConflicts(sources, destDir ?? "");
      if (!resolved) return undefined;
      action = resolved.action;
      overrides = resolved.overrides;
    }
    const id = await enqueueTaskWithConflicts(kind, sources, destDir, action, overrides);
    await startTask(id);
    return waitForTask(id);
  }

  onMount(() => {
    const onTasksChanged = () => void refreshCurrent();
    window.addEventListener("tasks-changed", onTasksChanged);
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void onDirectoryChanged((paths) => {
      if (opening) return;
      const current = path();
      if (!current || current === HOME_PATH || current === APPLICATIONS_PATH) return;
      if (paths.includes(current)) void refreshCurrent();
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => undefined);
    onCleanup(() => {
      disposed = true;
      unlisten?.();
      window.removeEventListener("tasks-changed", onTasksChanged);
      if (watchedPath) void unwatchDirectory(watchedPath).catch(() => undefined);
    });
  });

  function handleSelect(entry: FileEntry, event?: MouseEvent) {
    if (event?.shiftKey && anchorPath()) {
      const list = visibleEntries();
      const anchor = list.findIndex((item) => item.path === anchorPath());
      const target = list.findIndex((item) => item.path === entry.path);
      if (anchor >= 0 && target >= 0) {
        const low = Math.min(anchor, target);
        const high = Math.max(anchor, target);
        setSelectedPaths(list.slice(low, high + 1).map((item) => item.path));
        return;
      }
    }
    if (event?.metaKey) {
      setSelectedPaths((prev) =>
        prev.includes(entry.path) ? prev.filter((item) => item !== entry.path) : [...prev, entry.path],
      );
      setAnchorPath(entry.path);
      return;
    }
    setSelectedPaths([entry.path]);
    setAnchorPath(entry.path);
  }

  function selectAll() {
    setSelectedPaths(visibleEntries().map((entry) => entry.path));
  }

  function clearSelection() {
    setSelectedPaths([]);
    setAnchorPath(undefined);
  }

  function selectionIndex(list: FileEntry[]): number {
    const current = selected();
    return current ? list.findIndex((item) => item.path === current.path) : -1;
  }

  function selectIndex(nextIndex: number, extend: boolean) {
    const list = visibleEntries();
    const target = list[nextIndex];
    if (!target) return;
    if (extend && anchorPath()) {
      const anchor = list.findIndex((item) => item.path === anchorPath());
      if (anchor >= 0) {
        const [low, high] = selectionRange(anchor, nextIndex);
        setSelectedPaths(list.slice(low, high + 1).map((item) => item.path));
        return;
      }
    }
    setSelectedPaths([target.path]);
    setAnchorPath(target.path);
  }

  function moveSelection(delta: number, extend: boolean) {
    const list = visibleEntries();
    if (list.length === 0) return;
    selectIndex(moveSelectionIndex(selectionIndex(list), list.length, delta), extend);
  }

  function moveSelectionPage(delta: number, extend: boolean, size: number) {
    const list = visibleEntries();
    if (list.length === 0) return;
    selectIndex(moveSelectionIndex(selectionIndex(list), list.length, delta * Math.max(1, size)), extend);
  }

  function moveSelectionToEdge(edge: "first" | "last", extend: boolean) {
    const list = visibleEntries();
    if (list.length === 0) return;
    selectIndex(edge === "first" ? 0 : list.length - 1, extend);
  }

  function batchRenamePrompt(paths: string[]) {
    const wanted = new Set(paths);
    const chosen = visibleEntries().filter((entry) => wanted.has(entry.path));
    if (chosen.length === 0) return;
    setDialog({ kind: "batchRename", entries: chosen });
  }

  function batchRenameSelected() {
    const paths = selectedPaths();
    if (paths.length > 0) batchRenamePrompt(paths);
  }

  /** Enter：单选重命名；多选打开批量重命名弹窗。 */
  function renameSelected() {
    const paths = selectedPaths();
    if (paths.length === 0) return;
    if (paths.length === 1) {
      const entry = selected();
      if (entry) renameEntryPrompt(entry);
      return;
    }
    batchRenamePrompt(paths);
  }

  function copySelection(paths: string[], cut: boolean) {
    if (paths.length > 0) setClipboard({ mode: cut ? "cut" : "copy", paths });
  }

  async function pasteInto(destDir: string) {
    const clip = clipboard();
    if (!clip) return;
    const kind: TaskKind = clip.mode === "copy" ? "copy" : "move";
    try {
      const task = await runTask(kind, clip.paths, destDir);
      if (!task) return;
      if (kind === "move" && task.status !== "cancelled") setClipboard(undefined);
      const currentPath = path();
      await open(currentPath, false);
      if (task.failures.length > 0) setError(t("tasks.failureMessage", task.failures[0]!.message));
      if (deps.behavior().selectAfterPaste && currentPath === destDir && task.completedPaths.length > 0) {
        const available = new Set(entries().map((entry) => entry.path));
        setSelectedPaths(task.completedPaths.filter((item) => available.has(item)));
      }
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function permanentDeleteNow(paths: string[]) {
    try {
      const report = await deletePermanent(paths);
      if (report.failures.length > 0) setError(t("ui.runtime.216", report.failures[0]!.message));
      setSelectedPaths([]);
      await open(path(), false);
    } catch (err) {
      setError(errorText(err));
    }
  }

  function permanentDeletePrompt(paths: string[]) {
    if (paths.length === 0) return;
    const subject = selectionSubject(
      paths.map(entryDisplayName),
      (name) => t("confirm.item_quote", name),
      (count) => t("confirm.selected_items", count),
    );
    setDialog({
      kind: "confirm",
      title: t("ui.358"),
      message: t("confirm.permanent_delete_message", subject),
      confirmLabel: t("ui.358"),
      danger: true,
      onConfirm: () => {
        setDialog(undefined);
        void permanentDeleteNow(paths);
      },
    });
  }

  async function putBackPrompt(paths: string[]) {
    if (paths.length === 0) return;
    try {
      const report = await putBackFromTrash(paths);
      if (report.failures.length > 0) setError(report.failures[0]!.message);
      setSelectedPaths([]);
      await open(path(), false);
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function emptyTrashNow() {
    try {
      await requestEmptyTrash();
      setSelectedPaths([]);
      await open(path(), false);
    } catch (err) {
      setError(t("ui.empty_trash_failed", errorText(err)));
    }
  }

  function emptyTrashPrompt() {
    setDialog({
      kind: "confirm",
      title: t("ui.362"),
      message: t("confirm.empty_trash_message"),
      confirmLabel: t("ui.362"),
      danger: true,
      onConfirm: () => {
        setDialog(undefined);
        void emptyTrashNow();
      },
    });
  }

  async function deleteToTrashNow(paths: string[]) {
    try {
      const task = await runTask("trash", paths, null);
      if (!task) return;
      setSelectedPaths([]);
      await open(path(), false);
      if (task.failures.length > 0) setError(t("tasks.failureMessage", task.failures[0]!.message));
    } catch (err) {
      setError(errorText(err));
    }
  }

  function deletePrompt(paths: string[]) {
    if (paths.length === 0) return;
    if (path() === TRASH_PATH) {
      permanentDeletePrompt(paths);
      return;
    }
    const label = paths.length === 1 ? (paths[0]?.split("/").pop() ?? paths[0] ?? "") : `${paths.length}`;
    if (!deps.behavior().confirmTrash) {
      void deleteToTrashNow(paths);
      return;
    }
    setDialog({
      kind: "confirm",
      title: t("ui.006"),
      message: t("confirm.trash_message", label),
      confirmLabel: t("ui.006"),
      danger: true,
      onConfirm: () => {
        setDialog(undefined);
        void deleteToTrashNow(paths);
      },
    });
  }

  async function renameEntryNow(entry: Pick<FileEntry, "path" | "name">, name: string) {
    if (name === entry.name) return;
    try {
      await renameEntry(entry.path, name);
      setSelectedPaths([]);
      await open(path(), false);
    } catch (err) {
      setError(errorText(err));
    }
  }

  function renameEntryPrompt(entry: Pick<FileEntry, "path" | "name">) {
    setDialog({
      kind: "prompt",
      title: t("ui.325"),
      initialValue: entry.name,
      onConfirm: (name) => {
        setDialog(undefined);
        void renameEntryNow(entry, name);
      },
    });
  }

  function uniqueEntryName(baseName: string, isDirectory: boolean): string {
    const existing = new Set(entries().map((entry) => entry.name.toLowerCase()));
    if (!existing.has(baseName.toLowerCase())) return baseName;
    let stem = baseName;
    let extension = "";
    if (!isDirectory) {
      const dot = baseName.lastIndexOf(".");
      if (dot > 0) {
        stem = baseName.slice(0, dot);
        extension = baseName.slice(dot);
      }
    }
    for (let number = 2; ; number++) {
      const candidate = `${stem} ${number}${extension}`;
      if (!existing.has(candidate.toLowerCase())) return candidate;
    }
  }

  async function createFolderPrompt() {
    try {
      const name = uniqueEntryName(t("archive.new_folder_name"), true);
      const created = await createFolder(path(), name);
      await open(path(), false);
      setSelectedPaths([created]);
      renameEntryPrompt({ path: created, name: created.split("/").pop() ?? name });
    } catch (err) {
      setError(errorText(err));
    }
  }

  function defaultNewFileName(extension: string): string {
    const ext = extension.toLowerCase();
    if (ext === ".docx" || ext === ".pages") return `${t("menu.new.document")}${ext}`;
    if (ext === ".xlsx" || ext === ".numbers") return `${t("menu.new.sheet")}${ext}`;
    if (ext === ".pptx" || ext === ".key") return `${t("menu.new.slides")}${ext}`;
    return `${t("menu.new.untitled")}${ext}`;
  }

  async function createFilePrompt(extension: string) {
    try {
      const name = defaultNewFileName(extension);
      const created = await createFile(path(), name);
      await open(path(), false);
      setSelectedPaths([created]);
      renameEntryPrompt({ path: created, name: created.split("/").pop() ?? name });
    } catch (err) {
      setError(errorText(err));
    }
  }

  function shortcutHint(id: string, fallback: string): string {
    return formatShortcut(deps.shortcuts()[id], fallback);
  }

  function selectionPathsFor(entry: FileEntry): string[] {
    return selectedPaths().includes(entry.path) ? selectedPaths() : [entry.path];
  }

  const runAction = (action: () => Promise<void>) => {
    void action().catch((err) => setError(errorText(err)));
  };

  /** 右键菜单打开时刷新「打开方式」与标签数据；信号更新后菜单会重新渲染。 */
  async function loadMenuData(entry?: FileEntry) {
    setOpenWithCandidates([]);
    const tasks: Promise<unknown>[] = [
      listOpenWithApps().then(setOpenWithApps).catch(() => undefined),
      listTags().then(setAllTags).catch(() => undefined),
      loadInstalledApps()
        .then(setInstalledApps)
        .catch(() => undefined),
      airdropSupported()
        .then(setAirdropAvailable)
        .catch(() => setAirdropAvailable(false)),
      localsendStatus()
        .then((status) => setLocalsendAvailable(status.enabled))
        .catch(() => setLocalsendAvailable(false)),
    ];
    if (entry) {
      tasks.push(
        tagsFor(entry.path)
          .then((list) => setEntryTagIds(list.map((tag) => tag.id)))
          .catch(() => setEntryTagIds([])),
        applicationsForPath(entry.path)
          .then(setOpenWithCandidates)
          .catch(() => setOpenWithCandidates([])),
      );
    } else {
      setEntryTagIds([]);
    }
    if (!homePath()) {
      ensureHomePath();
    }
    await Promise.all(tasks);
  }

  function revealItem(targets: string[], iconImage?: string): ContextMenuItem {
    return {
      label: t("ui.runtime.086"),
      iconImage,
      icon: { variant: "glyph", name: "folder" },
      onSelect: () => runAction(() => revealInFinder(targets)),
    };
  }

  function terminalItem(targetPath: string, iconImage?: string): ContextMenuItem {
    return {
      label: t("ui.584"),
      iconImage,
      icon: { variant: "glyph", name: "app-window" },
      onSelect: () => runAction(() => openInTerminal(targetPath)),
    };
  }

  function appItem(
    app: OpenWithApp,
    targets: string[],
    topLevel: boolean,
    terminalPath: string,
  ): ContextMenuItem {
    const iconImage = appIconSrc(app.iconBase64);
    if (app.bundleId === BUILTIN_REVEAL_IN_FINDER) return revealItem(targets, iconImage);
    if (app.bundleId === BUILTIN_OPEN_IN_TERMINAL) return terminalItem(terminalPath, iconImage);
    return {
      label: topLevel ? t("breadcrumb.open-app", app.label) : app.label,
      iconImage,
      icon: { variant: "glyph", name: "app-window" },
      onSelect: () => runAction(() => openWithApp(targets, app.bundleId)),
    };
  }

  function candidateItem(app: AppCandidate, targets: string[]): ContextMenuItem {
    return {
      label: app.name,
      iconImage: appIconSrc(app.iconBase64),
      icon: { variant: "glyph", name: "app-window" },
      onSelect: () => runAction(() => openWithApp(targets, app.bundleId)),
    };
  }

  /** 首层直接显示的打开方式：置顶的内置动作在前，其后是置顶的普通应用。 */
  function topLevelOpenWithItems(
    targets: string[],
    terminalPath: string,
    includeReveal: boolean,
  ): ContextMenuItem[] {
    const apps = openWithApps();
    const items: ContextMenuItem[] = [];
    for (const app of apps) {
      if (!app.isTopLevel || !isBuiltinOpenWith(app.bundleId)) continue;
      if (app.bundleId === BUILTIN_REVEAL_IN_FINDER && !includeReveal) continue;
      items.push(appItem(app, targets, true, terminalPath));
    }
    for (const app of apps) {
      if (!app.isTopLevel || isBuiltinOpenWith(app.bundleId)) continue;
      items.push(appItem(app, targets, true, terminalPath));
    }
    return items;
  }

  /** 「打开方式」子菜单：已配置应用与内置动作 + 系统候选应用（去重），末尾固定有「其他…」。 */
  function openWithSubmenuItems(
    targets: string[],
    terminalPath: string,
    includeReveal: boolean,
    includeOther = true,
    candidates: AppCandidate[] = [],
  ): ContextMenuItem[] {
    const apps = openWithApps();
    const items: ContextMenuItem[] = [];
    const shown = new Set<string>();
    for (const app of apps) {
      shown.add(app.bundleId);
      if (app.isTopLevel || isBuiltinOpenWith(app.bundleId)) continue;
      items.push(appItem(app, targets, false, terminalPath));
    }
    for (const app of apps) {
      if (app.isTopLevel || !isBuiltinOpenWith(app.bundleId)) continue;
      if (app.bundleId === BUILTIN_REVEAL_IN_FINDER && !includeReveal) continue;
      items.push(appItem(app, targets, false, terminalPath));
    }
    for (const app of candidates) {
      if (shown.has(app.bundleId) || isBuiltinOpenWith(app.bundleId)) continue;
      shown.add(app.bundleId);
      items.push(candidateItem(app, targets));
    }
    if (!includeOther) return items;
    if (items.length > 0) items.push({ separator: true });
    items.push({
      label: t("ui.755"),
      icon: { variant: "glyph", name: "app-window" },
      onSelect: () =>
        runAction(async () => {
          const picked = await chooseApplication();
          if (picked) await openWithApp(targets, picked.bundleId);
        }),
    });
    return items;
  }

  async function toggleTag(tag: Tag, targets: string[], primaryPath: string) {
    for (const target of targets) {
      const current = await tagsFor(target).catch(() => [] as Tag[]);
      const ids = current.map((item) => item.id);
      const next = ids.includes(tag.id) ? ids.filter((id) => id !== tag.id) : [...ids, tag.id];
      await setFileTags(target, next);
    }
    const updated = await tagsFor(primaryPath).catch(() => [] as Tag[]);
    setEntryTagIds(updated.map((item) => item.id));
  }

  async function assignTag(name: string, targets: string[], primaryPath: string) {
    const tag = await createTag(name, null);
    for (const target of targets) {
      const current = await tagsFor(target).catch(() => [] as Tag[]);
      const ids = current.map((item) => item.id);
      if (!ids.includes(tag.id)) await setFileTags(target, [...ids, tag.id]);
    }
    setAllTags(await listTags().catch(() => allTags()));
    const updated = await tagsFor(primaryPath).catch(() => [] as Tag[]);
    setEntryTagIds(updated.map((item) => item.id));
  }

  async function createAndAssignTag(targets: string[], primaryPath: string) {
    setDialog({
      kind: "prompt",
      title: t("ui.321"),
      initialValue: "",
      onConfirm: (name) => {
        setDialog(undefined);
        void runAction(() => assignTag(name, targets, primaryPath));
      },
    });
  }

  function tagMenuItems(targets: string[], primaryPath: string): ContextMenuItem[] {
    const items: ContextMenuItem[] = allTags().map((tag) => ({
      label: tag.name,
      checked: entryTagIds().includes(tag.id),
      onSelect: () => runAction(() => toggleTag(tag, targets, primaryPath)),
    }));
    if (items.length > 0) items.push({ separator: true });
    items.push({
      label: t("ui.366"),
      onSelect: () => runAction(() => createAndAssignTag(targets, primaryPath)),
    });
    return items;
  }

  async function moveTo(targets: string[], destination: string) {
    const task = await runTask("move", targets, destination);
    if (!task) return;
    setSelectedPaths([]);
    await open(path(), false);
    if (task.failures.length > 0) setError(t("tasks.failureMessage", task.failures[0]!.message));
  }

  /** 撤销最近一次文件操作（任务队列优先，其次批量重命名）。 */
  async function undoLast() {
    try {
      const result = await undoLastOperation();
      if (!result) {
        setError(t("ui.runtime.218"));
        return;
      }
      await refreshCurrent();
    } catch (err) {
      setError(errorText(err));
    }
  }

  function moveToMenuItems(targets: string[]): ContextMenuItem[] {
    const destinations: { path: string; label: string }[] = [];
    const seen = new Set<string>();
    const add = (target: string, label: string) => {
      if (!target || seen.has(target)) return;
      seen.add(target);
      destinations.push({ path: target, label });
    };
    for (const pin of deps.pins()) add(pin, folderBaseName(pin));
    const home = homePath();
    if (home) {
      add(`${home}/Desktop`, t("sidebar.desktop"));
      add(`${home}/Documents`, t("sidebar.documents"));
      add(`${home}/Downloads`, t("sidebar.downloads"));
    }
    const items: ContextMenuItem[] = destinations
      .filter((destination) => canMoveTo(targets, destination.path))
      .map((destination) => ({
        label: destination.label,
        icon: { variant: "glyph", name: "folder" },
        onSelect: () => runAction(() => moveTo(targets, destination.path)),
      }));
    if (items.length > 0) items.push({ separator: true });
    items.push({
      label: t("ui.361"),
      icon: { variant: "glyph", name: "folder" },
      onSelect: () =>
        runAction(async () => {
          const destination = await chooseFolder();
          if (destination) await moveTo(targets, destination);
        }),
    });
    return items;
  }

  function newFileMenuItems(): ContextMenuItem[] {
    const items: ContextMenuItem[] = [
      {
        label: t("tasks.literal.032"),
        icon: { variant: "glyph", name: "folder" },
        shortcut: shortcutHint("file.newFolder", "⇧⌘N"),
        onSelect: () => void createFolderPrompt(),
      },
      {
        label: t("ui.runtime.167"),
        icon: { variant: "glyph", name: "file-text" },
        shortcut: shortcutHint("file.new", "⌥⌘N"),
        onSelect: () => void createFilePrompt(".txt"),
      },
      {
        label: t("menu.new.markdown"),
        icon: { variant: "glyph", name: "file-text" },
        onSelect: () => void createFilePrompt(".md"),
      },
      {
        label: t("menu.new.json"),
        icon: { variant: "glyph", name: "file-text" },
        onSelect: () => void createFilePrompt(".json"),
      },
    ];
    const installed = new Set(installedApps().map((app) => app.bundleId));
    const appItems = NEW_FILE_APPS.filter((item) => item.bundleIds.some((bundleId) => installed.has(bundleId)));
    if (appItems.length > 0) {
      items.push({ separator: true });
      for (const item of appItems) {
        items.push({
          label: t(item.labelKey),
          icon: { variant: "glyph", name: "app-window" },
          onSelect: () => void createFilePrompt(item.extension),
        });
      }
    }
    return items;
  }

  async function sendViaLocalSend(targets: string[]) {
    setDialog({
      kind: "prompt",
      title: t("localsend.send_by_ip"),
      initialValue: "",
      onConfirm: (address) => {
        setDialog(undefined);
        promptLocalSendPort(address, targets);
      },
    });
  }

  function promptLocalSendPort(address: string, targets: string[]) {
    setDialog({
      kind: "prompt",
      title: t("ui.497"),
      initialValue: "53317",
      onConfirm: (portText) => {
        setDialog(undefined);
        const port = Number(portText);
        if (!Number.isInteger(port) || port < 1 || port > 65535) {
          setError(t("ui.runtime.239"));
          return;
        }
        void runAction(async () => {
          const device = await localsendConnect(address, port);
          await localsendSend(device, targets);
        });
      },
    });
  }

  function sendMenuItems(targets: string[]): ContextMenuItem[] {
    const items: ContextMenuItem[] = [];
    if (airdropAvailable()) {
      items.push({
        label: t("airdrop.send"),
        icon: { variant: "glyph", name: "send" },
        onSelect: () => runAction(() => airdropSend(targets)),
      });
    }
    if (localsendAvailable()) {
      items.push({
        label: t("localsend.send_by_ip"),
        icon: { variant: "glyph", name: "send" },
        onSelect: () => runAction(() => sendViaLocalSend(targets)),
      });
    }
    return items;
  }

  /** 右键菜单项与顺序：快捷行（重命名/拷贝/剪切/删除）→ 打开/打开方式/包内容 → 文件操作 → 复制路径 → 置顶打开方式 → 固定 → 标签 → 简介。 */
  function entryMenuItems(entry: FileEntry): ContextMenuItem[] {
    const targets = selectionPathsFor(entry);
    if (path() === TRASH_PATH) {
      return [
        { label: t("trash.put_back"), onSelect: () => void putBackPrompt(targets) },
        { separator: true },
        {
          label: t("ui.358"),
          icon: { variant: "glyph", name: "delete" },
          danger: true,
          onSelect: () => void permanentDeletePrompt(targets),
        },
      ];
    }
    const isDir = entry.kind === "directory";
    const bundle = isAppBundle(entry);
    const items: ContextMenuItem[] = [];
    const batchRename = targets.length > 1;
    items.push({
      label: batchRename ? t("ui.349", targets.length) : t("ui.325"),
      icon: { variant: "glyph", name: "rename" },
      shortcut: "↩",
      quickAction: true,
      onSelect: () => {
        if (batchRename) batchRenamePrompt(targets);
        else void renameEntryPrompt(entry);
      },
    });
    items.push({
      label: t("ui.348"),
      icon: { variant: "glyph", name: "copy" },
      shortcut: shortcutHint("file.copy", "⌘C"),
      quickAction: true,
      onSelect: () => copySelection(targets, false),
    });
    items.push({
      label: t("ui.007"),
      icon: { variant: "glyph", name: "cut" },
      shortcut: shortcutHint("file.cut", "⌘X"),
      quickAction: true,
      onSelect: () => copySelection(targets, true),
    });
    items.push({
      label: t("ui.006"),
      icon: { variant: "glyph", name: "delete" },
      shortcut: shortcutHint("file.delete", "⌘⌫"),
      quickAction: true,
      onSelect: () => void deletePrompt(targets),
    });

    items.push({
      label: t("p2.contextOpen"),
      icon: { variant: "glyph", name: "open" },
      onSelect: () => {
        if (isDir && !bundle) openEntry(entry);
        else runAction(() => openEntries(targets));
      },
    });
    if (!isDir) {
      items.push({
        label: t("p2.contextQuicklook"),
        icon: { variant: "glyph", name: "preview" },
        onSelect: () => void quicklookOpen(entry.path).catch(() => undefined),
      });
    }
    items.push({
      label: t("ui.180"),
      icon: { variant: "glyph", name: "app-window" },
      submenu: openWithSubmenuItems(targets, entry.path, true, true, openWithCandidates()),
    });
    if (bundle) {
      items.push({
        label: t("ui.347"),
        icon: { variant: "glyph", name: "folder" },
        onSelect: () => void open(entry.path),
      });
    }
    items.push({ separator: true });
    items.push({
      label: t("ui.359"),
      icon: { variant: "glyph", name: "folder" },
      submenu: moveToMenuItems(targets),
    });
    const sendItems = sendMenuItems(targets);
    if (sendItems.length > 0) {
      items.push({
        label: t("context.send"),
        icon: { variant: "glyph", name: "send" },
        submenu: sendItems,
      });
    }
    items.push({ separator: true });
    items.push({
      label: t("ui.355"),
      icon: { variant: "glyph", name: "copy-path" },
      shortcut: shortcutHint("file.copyPath", "⇧⌘C"),
      onSelect: () =>
        void navigator.clipboard
          ?.writeText(targets.map((target) => realPath(target, homePath())).join("\n"))
          .catch(() => undefined),
    });
    if (parentPath(entry.path) !== path()) {
      items.push({
        label: t("breadcrumb.open-containing"),
        onSelect: () =>
          runAction(async () => {
            await open(parentPath(entry.path));
            setSelectedPaths([entry.path]);
          }),
      });
    }
    if (!isDir) {
      items.push({
        label: t("p2.contextPromise"),
        icon: { variant: "glyph", name: "copy" },
        onSelect: () => void copyFilePromises(targets).catch(() => undefined),
      });
    }
    const topLevel = topLevelOpenWithItems(targets, entry.path, true);
    items.push({ separator: true });
    if (topLevel.length > 0) items.push(...topLevel);
    if (isDir) {
      items.push({ separator: true });
      const pinned = deps.pins().includes(entry.path);
      items.push({
        label: t(pinned ? "sidebar.unpin" : "ui.356"),
        icon: { variant: "glyph", name: "pin" },
        onSelect: () => deps.onTogglePin(entry.path),
      });
    }
    items.push({
      label: t("ui.322"),
      icon: { variant: "glyph", name: "tag" },
      submenu: tagMenuItems(targets, entry.path),
    });
    items.push({ separator: true });
    items.push({
      label: t("ui.357"),
      shortcut: shortcutHint("file.info", "⌘I"),
      icon: { variant: "glyph", name: "info" },
      onSelect: () => setInfoOpen(true),
    });
    return items;
  }

  function backgroundMenuItems(): ContextMenuItem[] {
    if (path() === TRASH_PATH) {
      return [
        {
          label: t("ui.362"),
          icon: { variant: "glyph", name: "delete" },
          danger: true,
          onSelect: () => void emptyTrashPrompt(),
        },
      ];
    }
    const items: ContextMenuItem[] = [
      {
        label: t("ui.021"),
        icon: { variant: "glyph", name: "plus" },
        submenu: newFileMenuItems(),
      },
      { separator: true },
      {
        label: t("ui.026"),
        icon: { variant: "glyph", name: "paste" },
        shortcut: shortcutHint("file.paste", "⌘V"),
        disabled: !clipboard(),
        onSelect: () => void pasteInto(path()),
      },
      { separator: true },
      {
        label: t("ui.344"),
        icon: { variant: "glyph", name: "refresh" },
        shortcut: shortcutHint("nav.refresh", "⌘R"),
        onSelect: () => void open(path(), false),
      },
    ];
    const topLevel = topLevelOpenWithItems([path()], path(), false);
    if (topLevel.length > 0) {
      items.push({ separator: true });
      items.push(...topLevel);
    }
    const submenu = openWithSubmenuItems([path()], path(), false, false);
    if (submenu.length > 0) {
      items.push({ separator: true });
      items.push({
        label: t("ui.180"),
        icon: { variant: "glyph", name: "app-window" },
        submenu,
      });
    }
    items.push({ separator: true });
    items.push({
      label: t("ui.355"),
      icon: { variant: "glyph", name: "copy-path" },
      shortcut: shortcutHint("file.copyPath", "⇧⌘C"),
      onSelect: () => void navigator.clipboard?.writeText(realPath(path(), homePath())).catch(() => undefined),
    });
    return items;
  }

  const openEntry = (entry: FileEntry) => {
    if (entry.kind === "directory" && !isAppBundle(entry)) {
      void open(entry.path);
      return;
    }
    runAction(() => openEntries([entry.path]));
  };

  const openMenu = (entry: FileEntry, event: MouseEvent) => {
    event.preventDefault();
    if (!selectedPaths().includes(entry.path)) {
      setSelectedPaths([entry.path]);
      setAnchorPath(entry.path);
    }
    void loadMenuData(entry);
    setMenu({ x: event.clientX, y: event.clientY, entry });
  };

  const openBackgroundMenu = (event: MouseEvent) => {
    const target = event.target as HTMLElement | null;
    if (target?.closest(".file-row, .icon-cell, .tree-row, .columns-item, .gallery-cell")) return;
    event.preventDefault();
    void loadMenuData();
    setMenu({ x: event.clientX, y: event.clientY });
  };

  return {
    initialized,
    path,
    homePath,
    entries,
    selectedPaths,
    total,
    loading,
    error,
    viewMode,
    viewScale,
    zoomIn: () => adjustViewScale(1),
    zoomOut: () => adjustViewScale(-1),
    sort,
    hide,
    history,
    infoOpen,
    previewOpen,
    menu,
    dialog,
    selected,
    visibleEntries,
    groups,
    open,
    ensureInitial,
    restoreSort,
    resetTo,
    close,
    back,
    forward,
    up,
    canBack: () => canGoBack(history()),
    canForward: () => canGoForward(history()),
    changeViewMode,
    changeSort,
    toggleInfo,
    togglePreview,
    toggleSortField,
    handleDefaultsChange,
    handleBehaviorChange,
    resetDirectoryPrefs,
    handleSelect,
    selectAll,
    clearSelection,
    moveSelection,
    moveSelectionPage,
    moveSelectionToEdge,
    renameSelected,
    batchRenameSelected,
    createFilePrompt,
    copySelection,
    pasteInto,
    deletePrompt,
    refreshCurrent,
    undoLast,
    emptyTrash: emptyTrashPrompt,
    openEntry,
    openMenu,
    openBackgroundMenu,
    runTask,
    entryMenuItems,
    backgroundMenuItems,
    setInfoOpen,
    setMenu,
    setDialog,
    recentList: deps.recent,
    pinList: deps.pins,
    shortcutMap: deps.shortcuts,
    sidebarSnapshot: deps.sidebar,
    openTools: deps.onOpenTools,
    doubleClickGoUp: () => deps.behavior().doubleClickGoUp,
  };
}

export type PaneState = ReturnType<typeof createPaneState>;

/** 状态栏单行：项数汇总、详情与位置容量。 */
function StatusBar(props: { state: PaneState }) {
  const s = props.state;
  const [disks, setDisks] = createSignal<DiskInfo[]>([]);
  const [mounts, setMounts] = createSignal<MountInfo[]>([]);

  onMount(() => {
    void diskList().then(setDisks).catch(() => undefined);
    void networkListMounts().then(setMounts).catch(() => undefined);
  });

  const summary = createMemo(() => {
    const paths = new Set(s.selectedPaths());
    const selected = s.entries().filter((entry) => paths.has(entry.path));
    const info = summarizeSelection(s.total(), selected);
    if (info.kind === "total") return t("operation.count", info.count);
    const count = t("ui.103", info.count);
    return info.bytes == null ? count : `${count} · ${formatSize(info.bytes)}`;
  });

  const location = createMemo(() => {
    const current = s.path();
    const mount = matchRoot(current, mounts().map((item) => ({ root: item.mountPoint, remote: item.remote })));
    if (mount) {
      const text = `${mount.remote} · ${t("ui.106")}`;
      return { text, tooltip: text, remote: true };
    }
    const disk = matchRoot(
      current,
      disks().map((item) => ({ root: item.path, freeBytes: item.freeBytes, totalBytes: item.totalBytes })),
    );
    if (!disk) return undefined;
    const available = formatDriveSize(Math.max(0, disk.freeBytes));
    return {
      text: t("ui.104", available),
      tooltip: t("ui.105", available, formatDriveSize(Math.max(0, disk.totalBytes))),
      remote: false,
    };
  });

  const detail = () => {
    const message = s.error();
    if (message) return { text: message, error: true };
    if (s.loading()) return { text: t("status.loading"), error: false };
    return undefined;
  };

  return (
    <footer class="status-bar">
      <div class="status-row">
        <span class="status-summary">{summary()}</span>
        <Show when={detail()}>
          {(info) => (
            <span class="status-detail" classList={{ "status-error": info().error }} title={info().text}>
              {info().text}
            </span>
          )}
        </Show>
        <Show when={location()}>
          {(loc) => (
            <span class="status-location" title={loc().tooltip}>
              <Show when={loc().remote}>
                <span class="status-dot" />
              </Show>
              <span class="status-location-text">{loc().text}</span>
            </span>
          )}
        </Show>
      </div>
    </footer>
  );
}

export function PaneView(props: {
  state?: PaneState;
  active: boolean;
  multi: boolean;
  onActivate: () => void;
}) {
  return (
    <Show
      when={props.state}
      fallback={<section class="pane" classList={{ active: props.active, multi: props.multi }} />}
    >
      {(state) => {
        const s = state;
        // 目录加载后立即按批预取原生文件夹图标，首屏直接显示系统图标。
        createEffect(() => {
          prefetchNativeFolderIcons(s().visibleEntries());
        });
        const confirmDialog = () => {
          const current = s().dialog();
          return current?.kind === "confirm" ? current : undefined;
        };
        const promptDialog = () => {
          const current = s().dialog();
          return current?.kind === "prompt" ? current : undefined;
        };
        const conflictDialog = () => {
          const current = s().dialog();
          return current?.kind === "conflict" ? current : undefined;
        };
        const batchRenameDialog = () => {
          const current = s().dialog();
          return current?.kind === "batchRename" ? current : undefined;
        };
        return (
          <section
            class="pane"
            classList={{ active: props.active, multi: props.multi }}
            style={{ "--view-scale": String(s().viewScale()) }}
            onMouseDown={props.onActivate}
            onFocusIn={props.onActivate}
          >
            <Toolbar
              path={s().path()}
              canBack={s().canBack()}
              canForward={s().canForward()}
              viewMode={s().viewMode()}
              sort={s().sort()}
              recent={s().recentList()}
              pins={s().pinList()}
              infoOpen={s().infoOpen()}
              previewOpen={s().previewOpen()}
              shortcuts={s().shortcutMap()}
              onNavigate={(target) => void s().open(target)}
              onBack={s().back}
              onForward={s().forward}
              onRefresh={() => void s().open(s().path(), false)}
              onViewMode={s().changeViewMode}
              onSortChange={s().changeSort}
              onResetDirectoryPrefs={s().resetDirectoryPrefs}
              onTogglePreview={s().togglePreview}
              onToggleInfo={s().toggleInfo}
              trashActive={s().path() === TRASH_PATH}
              onEmptyTrash={() => void s().emptyTrash()}
              homePath={s().homePath()}
            />
            <Show when={s().path() === HOME_PATH}>
              <HomeView
                sidebar={s().sidebarSnapshot()}
                recent={s().recentList().filter((p) => p !== HOME_PATH && p !== TRASH_PATH)}
                pins={s().pinList()}
                onOpenPath={(target) => void s().open(target)}
                onOpenFile={(target) => void openEntries([target]).catch(() => undefined)}
                onOpenTools={s().openTools}
              />
            </Show>
            <Show when={s().path() !== HOME_PATH}>
              <div class="content" data-drop-dir={s().path()} onContextMenu={s().openBackgroundMenu}>
                <Switch>
                  <Match when={s().viewMode() === "list"}>
                    <FileList
                      groups={s().groups()}
                      viewScale={s().viewScale()}
                      selectedPaths={s().selectedPaths()}
                      sortField={s().sort().sortField}
                      sortAscending={s().sort().sortAscending}
                      onSort={s().toggleSortField}
                      onSelect={s().handleSelect}
                      onOpen={s().openEntry}
                      onContextMenu={s().openMenu}
                      onEmptyDoubleClick={() => s().doubleClickGoUp() && s().up()}
                      folderPath={s().path()}
                    />
                  </Match>
                  <Match when={s().viewMode() === "grid"}>
                    <IconGrid
                      groups={s().groups()}
                      viewScale={s().viewScale()}
                      selectedPaths={s().selectedPaths()}
                      onSelect={s().handleSelect}
                      onOpen={s().openEntry}
                      onContextMenu={s().openMenu}
                      onEmptyDoubleClick={() => s().doubleClickGoUp() && s().up()}
                    />
                  </Match>
                  <Match when={s().viewMode() === "tree"}>
                    <TreeView
                      groups={s().groups()}
                      viewScale={s().viewScale()}
                      sort={s().sort()}
                      hide={s().hide()}
                      selectedPaths={s().selectedPaths()}
                      onSelect={s().handleSelect}
                      onOpen={s().openEntry}
                      onContextMenu={s().openMenu}
                    />
                  </Match>
                  <Match when={s().viewMode() === "columns"}>
                    <ColumnsView
                      path={s().path()}
                      entries={s().visibleEntries()}
                      sort={s().sort()}
                      hide={s().hide()}
                      selectedPaths={s().selectedPaths()}
                      onSelect={s().handleSelect}
                      onOpen={s().openEntry}
                      onContextMenu={s().openMenu}
                    />
                  </Match>
                  <Match when={s().viewMode() === "gallery"}>
                    <GalleryView
                      groups={s().groups()}
                      selectedPaths={s().selectedPaths()}
                      onSelect={s().handleSelect}
                      onOpen={s().openEntry}
                      onContextMenu={s().openMenu}
                      folderPath={s().path()}
                    />
                  </Match>
                </Switch>
                <Show when={s().previewOpen()}>
                  <PreviewPanel entry={s().selected()} onClose={s().togglePreview} />
                </Show>
                <Show when={s().infoOpen()}>
                  <InfoPanel
                    entry={s().selected()}
                    currentPath={s().path()}
                    total={s().total()}
                    homePath={s().homePath()}
                    onClose={() => s().setInfoOpen(false)}
                    onEjected={() => void s().open(parentPath(s().path()))}
                  />
                </Show>
              </div>
              <StatusBar state={s()} />
            </Show>
            <Show when={s().menu()}>
              {(m) => (
                <ContextMenu
                  x={m().x}
                  y={m().y}
                  onClose={() => s().setMenu(undefined)}
                  items={m().entry ? s().entryMenuItems(m().entry!) : s().backgroundMenuItems()}
                />
              )}
            </Show>
            <Show when={confirmDialog()}>
              {(d) => (
                <ConfirmDialog
                  open
                  title={d().title}
                  message={d().message}
                  confirmLabel={d().confirmLabel}
                  danger={d().danger}
                  onConfirm={() => {
                    const action = d().onConfirm;
                    s().setDialog(undefined);
                    action();
                  }}
                  onCancel={() => s().setDialog(undefined)}
                />
              )}
            </Show>
            <Show when={promptDialog()}>
              {(d) => (
                <PromptDialog
                  open
                  title={d().title}
                  initialValue={d().initialValue}
                  confirmLabel={d().confirmLabel}
                  onConfirm={(value) => {
                    const action = d().onConfirm;
                    s().setDialog(undefined);
                    action(value);
                  }}
                  onCancel={() => s().setDialog(undefined)}
                />
              )}
            </Show>
            <Show when={conflictDialog()}>
              {(d) => (
                <ConflictDialog
                  open
                  sourceName={d().sourceName}
                  destPath={d().destPath}
                  onChoose={(action, applyToRemaining) => d().onChoose(action, applyToRemaining)}
                  onCancel={() => d().onCancel()}
                />
              )}
            </Show>
            <Show when={batchRenameDialog()}>
              {(d) => (
                <BatchRenameDialog
                  entries={d().entries}
                  onClose={() => s().setDialog(undefined)}
                  onChanged={() => void s().refreshCurrent()}
                />
              )}
            </Show>
          </section>
        );
      }}
    </Show>
  );
}
