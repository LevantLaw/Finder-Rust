import { batch, createEffect, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import {
  createFolder,
  getSetting,
  getTheme,
  listDir,
  listShortcuts,
  newWindow,
  quicklookOpen,
  setSetting,
  sidebarSnapshot,
  taskSnapshot,
  type SidebarSnapshot,
  type TaskSnapshot,
  type TaskStatus,
} from "../lib/ipc";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { t } from "../i18n";
import { parseSession, serializeSession, SESSION_KEY } from "../lib/session";
import { TitleBar } from "../components/titlebar/TitleBar";
import { PromptDialog } from "../components/dialogs/PromptDialog";
import { NetworkView } from "../features/network/NetworkView";
import { DeliveryView } from "../features/delivery/DeliveryView";
import { ToolsView } from "../features/tools/ToolsView";
import {
  DEFAULT_HIDE,
  DEFAULT_SORT,
  parseGlobalSettings,
  toggleDotVisibility,
  type HideSettings,
  type SortSettings,
} from "../features/file-list/sort";
import { PaneView, createPaneState } from "../features/panes/Pane";
import { resolveDefaultStartPath } from "../features/panes/tabs";
import { PaneLayoutGrid, paneLayoutDef, type PaneLayout } from "../features/panes/PaneLayout";
import { isPaneLayout, panePoolIndex, planLayoutChange } from "../features/panes/layout";
import { SearchOverlay } from "../features/search/SearchOverlay";
import { installFileDropHandler, setDropRunner } from "../features/drag-drop/drop-actions";
import { TaskPanel } from "../features/tasks/TaskPanel";
import { countActiveTasks } from "../features/tasks/task-model";
import { SettingsView, type BehaviorPatch, type DefaultsPatch } from "../features/settings/SettingsView";
import { applyTheme } from "../features/settings/theme-apply";
import { loadThumbnailSettings } from "../features/thumbnails/thumbnail-settings";
import { loadFolderPhotoCovers } from "../components/icon/folder-icon-cache";
import { initLanguage } from "../i18n";
import { Sidebar } from "../features/sidebar/Sidebar";
import { addPin, filterSidebarSnapshot, loadPrefs, removePin, serializePrefs } from "../features/sidebar/sidebar-model";
import { addRecent } from "../features/toolbar/omnibox";
import { normalizePath, realPath } from "../features/toolbar/path";
import { HOME_PATH } from "../features/home/HomeView";
import { pageStep } from "../features/panes/selection";
import { isTextInputTarget, matchesAnyShortcut } from "../lib/shortcuts";
import type { ViewMode } from "../lib/session";

const SIDEBAR_KEY = "finder-rust.sidebar";
const MAX_PANES = 4;

export function App() {
  const currentWindow = getCurrentWindow();
  const isMainWindow = currentWindow.label === "main";
  const [confirmTrash, setConfirmTrash] = createSignal(true);
  const [selectAfterPaste, setSelectAfterPaste] = createSignal(true);
  const [doubleClickGoUp, setDoubleClickGoUp] = createSignal(false);
  const [sidebarHidden, setSidebarHidden] = createSignal<Record<string, boolean>>({});
  const [sidebar, setSidebar] = createSignal<SidebarSnapshot>();
  const [recent, setRecent] = createSignal<string[]>([]);
  const [pins, setPins] = createSignal<string[]>(loadSidebarPins());
  const [ready, setReady] = createSignal(false);
  const [settingsOpen, setSettingsOpen] = createSignal(false);
  const [searchOpen, setSearchOpen] = createSignal(false);
  const [searchScope, setSearchScope] = createSignal<"current" | "global">("current");
  const [networkOpen, setNetworkOpen] = createSignal(false);
  const [deliveryOpen, setDeliveryOpen] = createSignal(false);
  const [toolsOpen, setToolsOpen] = createSignal(false);
  const [tasksOpen, setTasksOpen] = createSignal(false);
  const [tasks, setTasks] = createSignal<TaskSnapshot[]>([]);
  const [paneLayout, setPaneLayout] = createSignal<PaneLayout>("Single");
  const [paneOrder, setPaneOrder] = createSignal<number[]>([0]);
  const [activePane, setActivePane] = createSignal(0);
  const [shortcuts, setShortcuts] = createSignal<Record<string, string>>({});
  const [shortcutAliases, setShortcutAliases] = createSignal<Record<string, string[]>>({});
  const [newFolderPane, setNewFolderPane] = createSignal<ReturnType<typeof createPaneState>>();

  function applyShortcuts(list: { id: string; binding: string; aliases?: string[] }[]) {
    setShortcuts(Object.fromEntries(list.map((item) => [item.id, item.binding])));
    setShortcutAliases(Object.fromEntries(list.map((item) => [item.id, item.aliases ?? []])));
  }

  const taskStatuses = new Map<string, TaskStatus>();
  let tasksPolling = false;

  /** 轮询任务队列；任务进入终态或撤销后通知各窗格刷新当前目录。 */
  async function refreshTasks() {
    if (tasksPolling) return;
    tasksPolling = true;
    try {
      const next = await taskSnapshot();
      let changed = false;
      for (const task of next) {
        const previous = taskStatuses.get(task.id);
        if (
          previous !== undefined &&
          previous !== task.status &&
          (task.status === "completed" ||
            task.status === "failed" ||
            task.status === "cancelled" ||
            task.status === "undone")
        ) {
          changed = true;
        }
        taskStatuses.set(task.id, task.status);
      }
      setTasks(next);
      if (changed) window.dispatchEvent(new Event("tasks-changed"));
    } catch {
      // 任务队列暂时不可用时保持上一次快照。
    } finally {
      tasksPolling = false;
    }
  }

  const activeTaskCount = createMemo(() => countActiveTasks(tasks()));

  // 全局默认值（app_settings 里的全局设置键），没有目录偏好的目录按它显示。
  let globalSort: SortSettings = DEFAULT_SORT;
  const [globalHide, setGlobalHide] = createSignal<HideSettings>(DEFAULT_HIDE);
  let globalViewMode: ViewMode = "grid";
  // 预览栏全局默认关闭：只在点工具栏按钮后打开。
  let globalPreviewOpen = false;

  function togglePin(target: string) {
    setPins((current) => {
      const next = current.includes(target) ? removePin(current, target) : addPin(current, target);
      try {
        const prefs = loadPrefs(localStorage.getItem(SIDEBAR_KEY));
        localStorage.setItem(SIDEBAR_KEY, serializePrefs({ ...prefs, pins: next }));
      } catch {
        // 存储不可用时只保留本次会话内的状态。
      }
      return next;
    });
  }

  /** 读取 DefaultStartPath 并解析成实际可用的起始目录（新建窗格与新窗口共用）。 */
  async function defaultStartPath(): Promise<string> {
    return resolveStartPath(await getSetting("DefaultStartPath").catch(() => null));
  }

  const panes = Array.from({ length: MAX_PANES }, () =>
    createPaneState({
      globalSort: () => globalSort,
      globalHide,
      globalViewMode: () => globalViewMode,
      globalPreviewOpen: () => globalPreviewOpen,
      behavior: () => ({ confirmTrash: confirmTrash(), selectAfterPaste: selectAfterPaste(), doubleClickGoUp: doubleClickGoUp() }),
      recent: () => recent(),
      addRecent: (target) => setRecent((list) => addRecent(list, target)),
      shortcuts: () => shortcuts(),
      pins: () => pins(),
      onTogglePin: togglePin,
      sidebar: () => sidebar(),
      onOpenTools: () => setToolsOpen(true),
      defaultStartPath,
    }),
  );

  const paneCount = () => paneOrder().length;
  const activeState = () =>
    panes[panePoolIndex(paneOrder(), Math.min(activePane(), paneOrder().length - 1))]!;
  /** ⌘L 编辑路径：打开当前窗格工具栏的面包屑输入框并聚焦。 */
  function focusPathInput() {
    const active: ParentNode = document.querySelector(".pane.active") ?? document;
    const input = active.querySelector<HTMLInputElement>(".omnibox-input");
    if (input) {
      input.focus();
      input.select();
      return;
    }
    active.querySelector<HTMLElement>(".breadcrumbs")?.click();
    queueMicrotask(() => {
      const opened = document.querySelector<HTMLInputElement>(".pane.active .omnibox-input");
      opened?.focus();
      opened?.select();
    });
  }

  function createFolderPrompt(pane: ReturnType<typeof createPaneState>) {
    setNewFolderPane(() => pane);
  }

  async function createFolderNow(pane: ReturnType<typeof createPaneState>, name: string) {
    try {
      await createFolder(pane.path(), name);
      await pane.open(pane.path(), false);
    } catch {
      // 窗格会在下一次加载时展示目录错误，这里不重复弹窗。
    }
  }

  function toggleFullscreen() {
    const win = getCurrentWindow();
    void win
      .isFullscreen()
      .then((full) => win.setFullscreen(!full))
      .catch(() => undefined);
  }

  const visibleSidebar = createMemo(() => {
    const snapshot = sidebar();
    return snapshot ? filterSidebarSnapshot(snapshot, sidebarHidden()) : snapshot;
  });

  async function loadGlobalDefaults() {
    const keys = ["ViewMode", "SortField", "SortAscending", "SortPriority", "GroupField", "HideSystemFiles", "HideDotFiles", "HideDotFolders"];
    const values: Record<string, string | null> = {};
    await Promise.all(
      keys.map(async (key) => {
        values[key] = await getSetting(key).catch(() => null);
      }),
    );
    const parsed = parseGlobalSettings((key) => values[key]);
    globalSort = parsed.sort;
    setGlobalHide(parsed.hide);
    const viewMode = values.ViewMode?.toLowerCase();
    globalViewMode =
      viewMode === "column" ? "columns" : viewMode === "list" || viewMode === "tree" || viewMode === "gallery" || viewMode === "grid" ? viewMode : "grid";
  }

  /** 读取行为类设置：确认移到废纸篓、粘贴后选中、双击空白返回与侧栏可见性。 */
  async function loadBehaviorSettings() {
    const keys = [
      "confirm_before_trash",
      "select_after_paste",
      "double_click_empty_area_go_up",
      "IsPreviewPaneVisible",
    ];
    const values: Record<string, string | null> = {};
    await Promise.all(
      keys.map(async (key) => {
        values[key] = await getSetting(key).catch(() => null);
      }),
    );
    setConfirmTrash(values.confirm_before_trash !== "false");
    setSelectAfterPaste(values.select_after_paste !== "false");
    setDoubleClickGoUp(values.double_click_empty_area_go_up === "true");
    globalPreviewOpen = values.IsPreviewPaneVisible === "true";
    const hidden: Record<string, boolean> = {};
    await Promise.all(
      ["trash", "home", "applications", "desktop", "documents", "downloads", "pictures", "music", "movies", "volume:/"].map(
        async (id) => {
          const settingKey = id === "home" ? "sidebar_show_username" : id === "volume:/" ? "sidebar_show_macintosh_hd" : `sidebar_show_${id}`;
          const raw = await getSetting(settingKey).catch(() => null);
          if (raw === "false") hidden[id] = true;
        },
      ),
    );
    setSidebarHidden(hidden);
  }

  function handleBehaviorChange(patch: BehaviorPatch) {
    if (patch.confirmTrash !== undefined) setConfirmTrash(patch.confirmTrash);
    if (patch.selectAfterPaste !== undefined) setSelectAfterPaste(patch.selectAfterPaste);
    if (patch.doubleClickGoUp !== undefined) setDoubleClickGoUp(patch.doubleClickGoUp);
  }

  function handleSidebarChange(id: string, visible: boolean) {
    setSidebarHidden((prev) => {
      const next = { ...prev };
      if (visible) delete next[id];
      else next[id] = true;
      return next;
    });
  }

  /** 窗格布局：窗格数量增减时保留左侧/上方窗格；新增窗格打开设置页的默认起始路径。 */
  async function changePaneLayout(layout: PaneLayout) {
    if (layout === paneLayout()) return;
    const plan = planLayoutChange(paneLayout(), layout);
    const nextOrder = plan.kept.map((index) => paneOrder()[index]!);
    if (plan.added > 0) {
      const added: number[] = [];
      for (let index = 0; index < MAX_PANES && added.length < plan.added; index++) {
        if (!nextOrder.includes(index)) added.push(index);
      }
      nextOrder.push(...added);
      const start = await defaultStartPath();
      batch(() => {
        setPaneLayout(layout);
        setPaneOrder(nextOrder);
        for (const index of added) panes[index]!.resetTo(start);
        setActivePane(nextOrder.length - 1);
      });
    } else if (plan.removed > 0) {
      const poolIndex = paneOrder()[activePane()];
      const removedPools = paneOrder().filter((_, slot) => !plan.kept.includes(slot));
      batch(() => {
        setPaneLayout(layout);
        setPaneOrder(nextOrder);
        for (const pool of removedPools) panes[pool]!.close();
        if (poolIndex !== undefined && nextOrder.includes(poolIndex)) setActivePane(nextOrder.indexOf(poolIndex));
        else setActivePane(0);
      });
    } else {
      batch(() => {
        setPaneLayout(layout);
        setPaneOrder(nextOrder);
        setActivePane((index) => Math.min(index, Math.max(0, nextOrder.length - 1)));
      });
    }
  }

  /** 设置页改了全局默认值：更新内存里的默认值，再让每个窗格在目录没单独设置过时立即生效。 */
  function handleDefaultsChange(patch: DefaultsPatch) {
    if (patch.sortField || patch.sortAscending !== undefined || patch.sortPriority || patch.groupField) {
      globalSort = {
        sortField: patch.sortField ?? globalSort.sortField,
        sortAscending: patch.sortAscending ?? globalSort.sortAscending,
        sortPriority: patch.sortPriority ?? globalSort.sortPriority,
        groupField: patch.groupField ?? globalSort.groupField,
      };
    }
    if (patch.viewMode) globalViewMode = patch.viewMode;
    let nextPatch = patch;
    if (patch.hide) {
      setGlobalHide({ ...patch.hide });
      nextPatch = { ...patch, hide: globalHide() };
    }
    for (const pane of panes) pane.handleDefaultsChange(nextPatch);
  }

  /** Finder 同款 ⌘⇧.：同时切换点文件与点文件夹，立即作用于所有窗格并写回全局设置键。 */
  function toggleDotFiles() {
    const next = toggleDotVisibility(globalHide());
    setGlobalHide(next);
    for (const pane of panes) pane.handleDefaultsChange({ hide: next });
    void setSetting("HideDotFiles", next.hideDotFiles ? "true" : "false").catch(() => undefined);
    void setSetting("HideDotFolders", next.hideDotFolders ? "true" : "false").catch(() => undefined);
  }

  // 会话变化时写入 SQLite 的 app_settings；只有主窗口写。
  createEffect(() => {
    if (!ready() || !isMainWindow) return;
    const pane = activeState();
    const snapshot = {
      path: pane.path(),
      history: pane.history(),
      recent: recent(),
      viewMode: pane.viewMode(),
      layout: paneLayout(),
      panes: paneOrder().map((index) => panes[index]!.path()),
      activePane: activePane(),
      sort: pane.sort(),
    };
    void setSetting(SESSION_KEY, serializeSession(snapshot)).catch(() => undefined);
  });

  onMount(() => {
    void refreshTasks();
    const timer = window.setInterval(() => void refreshTasks(), 400);
    onCleanup(() => window.clearInterval(timer));
  });

  // 系统拖入/拖出：监听 webview 的文件拖放事件，落点按 [data-drop-dir] / [data-drop-pin] 解析。
  onMount(() => {
    setDropRunner((kind, sources, destDir) => activeState().runTask(kind, sources, destDir));
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void installFileDropHandler()
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => undefined);
    onCleanup(() => {
      disposed = true;
      unlisten?.();
      setDropRunner(null);
    });
  });

  onMount(() => {
    void initLanguage();
    getTheme()
      .then(applyTheme)
      .catch(() => undefined);

    sidebarSnapshot()
      .then(setSidebar)
      .catch(() => undefined);
    listShortcuts()
      .then(applyShortcuts)
      .catch(() => undefined);

    void (async () => {
      await Promise.all([loadGlobalDefaults(), loadBehaviorSettings(), loadThumbnailSettings(), loadFolderPhotoCovers()]);
      const settingRaw = await getSetting("DefaultPaneLayout").catch(() => null);
      const settingLayout: PaneLayout = isPaneLayout(settingRaw) ? settingRaw : "Single";
      let restored = parseSession(null);
      let raw: string | null = null;
      try {
        raw = await getSetting(SESSION_KEY);
        restored = parseSession(raw);
      } catch {
        // 读取失败时用默认会话。
      }
      setRecent(restored.recent);
      const startPath = await resolveStartPath(await getSetting("DefaultStartPath").catch(() => null));
      let layout: PaneLayout;
      let paths: string[];
      let active: number;
      if (isMainWindow) {
        layout = restored.layout ?? settingLayout;
        paths = restored.panes?.length ? [...restored.panes] : [raw == null ? startPath : restored.path];
        active = restored.activePane ?? 0;
      } else {
        layout = settingLayout;
        paths = [startPath];
        active = 0;
      }
      const count = paneLayoutDef(layout).slots.length;
      while (paths.length < count) paths.push(startPath);
      const activeIndex = Math.max(0, Math.min(active, count - 1));
      batch(() => {
        setPaneLayout(layout);
        setPaneOrder(Array.from({ length: count }, (_, index) => index));
        setActivePane(activeIndex);
        if (isMainWindow && restored.sort) panes[activeIndex]!.restoreSort(restored.sort);
        setReady(true);
      });
      for (let index = 0; index < count; index++) panes[index]!.ensureInitial(paths[index]!);
    })();

    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const bindings = shortcuts();
      const aliases = shortcutAliases();
      const hit = (id: string) => matchesAnyShortcut(e, bindings[id], aliases[id]);
      // 关闭窗口是窗口级操作，焦点在输入框或弹窗里时也照常生效。
      if (hit("window.close")) {
        e.preventDefault();
        void currentWindow.close().catch(() => undefined);
        return;
      }
      if (isTextInputTarget(target)) return;
      const pane = activeState();
      const modalOpen =
        settingsOpen() ||
        searchOpen() ||
        networkOpen() ||
        deliveryOpen() ||
        toolsOpen() ||
        tasksOpen() ||
        newFolderPane() !== undefined ||
        panes.some((item) => item.dialog() !== undefined);

      // 搜索快捷键在搜索浮层内可用于关闭；其他弹窗打开时一律不触发。⌘F 当前目录、⌘K 全局。
      if (hit("search.page") || hit("search.global")) {
        if (!modalOpen || searchOpen()) {
          e.preventDefault();
          if (searchOpen()) {
            setSearchOpen(false);
          } else {
            setSearchScope(hit("search.global") ? "global" : "current");
            setSearchOpen(true);
          }
        }
        return;
      }
      // Esc 先关闭最上层弹层/预览，再清空选择；弹窗打开时也要能关。
      if (hit("fixed.escape")) {
        if (searchOpen()) {
          e.preventDefault();
          setSearchOpen(false);
        } else if (settingsOpen()) {
          e.preventDefault();
          setSettingsOpen(false);
        } else if (networkOpen()) {
          e.preventDefault();
          setNetworkOpen(false);
        } else if (deliveryOpen()) {
          e.preventDefault();
          setDeliveryOpen(false);
        } else if (toolsOpen()) {
          e.preventDefault();
          setToolsOpen(false);
        } else if (tasksOpen()) {
          e.preventDefault();
          setTasksOpen(false);
        } else if (newFolderPane() !== undefined) {
          e.preventDefault();
          setNewFolderPane(undefined);
        } else {
          const dialogPane = panes.find((item) => item.dialog() !== undefined);
          if (dialogPane) {
            e.preventDefault();
            dialogPane.setDialog(undefined);
          } else if (pane.previewOpen()) {
            e.preventDefault();
            pane.togglePreview();
          } else if (pane.selectedPaths().length > 0) {
            e.preventDefault();
            pane.clearSelection();
          }
        }
        return;
      }
      if (modalOpen) return;

      // Finder 同款：⌘⇧. 切换点文件与点文件夹显示。
      if (hit("view.toggleHidden")) {
        e.preventDefault();
        toggleDotFiles();
      } else if (e.metaKey && e.altKey && e.shiftKey && e.key.toLowerCase() === "n") {
        // 新建文件夹的默认键是 ⌘⇧N，网络位置入口移到 ⌘⌥⇧N。
        e.preventDefault();
        setNetworkOpen((open) => !open);
      } else if (e.metaKey && e.shiftKey && e.key.toLowerCase() === "d") {
        e.preventDefault();
        setDeliveryOpen((open) => !open);
      } else if (e.metaKey && e.shiftKey && e.key.toLowerCase() === "i") {
        e.preventDefault();
        setToolsOpen((open) => !open);
      } else if (hit("app.settings")) {
        e.preventDefault();
        setSettingsOpen(true);
      } else if (hit("app.newWindow")) {
        e.preventDefault();
        void newWindow().catch(() => undefined);
      } else if (hit("nav.path")) {
        e.preventDefault();
        focusPathInput();
      } else if (hit("nav.home")) {
        e.preventDefault();
        void pane.open(HOME_PATH);
      } else if (hit("nav.back") || (e.altKey && e.key === "ArrowLeft")) {
        e.preventDefault();
        pane.back();
      } else if (hit("nav.forward") || (e.altKey && e.key === "ArrowRight")) {
        e.preventDefault();
        pane.forward();
      } else if (hit("nav.up")) {
        e.preventDefault();
        pane.up();
      } else if (hit("nav.refresh")) {
        e.preventDefault();
        void pane.open(pane.path(), false);
      } else if (hit("window.fullscreen")) {
        e.preventDefault();
        toggleFullscreen();
      } else {
        if (pane.path() === HOME_PATH) return;
        if (hit("view.grid")) {
          e.preventDefault();
          pane.changeViewMode("grid");
        } else if (hit("view.list")) {
          e.preventDefault();
          pane.changeViewMode("list");
        } else if (hit("view.tree")) {
          e.preventDefault();
          pane.changeViewMode("tree");
        } else if (hit("view.column")) {
          e.preventDefault();
          pane.changeViewMode("columns");
        } else if (hit("view.gallery")) {
          e.preventDefault();
          pane.changeViewMode("gallery");
        } else if (hit("view.zoomIn")) {
          e.preventDefault();
          pane.zoomIn();
        } else if (hit("view.zoomOut")) {
          e.preventDefault();
          pane.zoomOut();
        } else if (hit("view.preview")) {
          e.preventDefault();
          pane.togglePreview();
        } else if (hit("file.selectAll")) {
          e.preventDefault();
          pane.selectAll();
        } else if (hit("file.copy")) {
          e.preventDefault();
          pane.copySelection(pane.selectedPaths(), false);
        } else if (hit("file.cut")) {
          e.preventDefault();
          pane.copySelection(pane.selectedPaths(), true);
        } else if (hit("file.paste")) {
          e.preventDefault();
          void pane.pasteInto(pane.path());
        } else if (hit("file.delete") || hit("fixed.delete")) {
          e.preventDefault();
          void pane.deletePrompt(pane.selectedPaths());
        } else if (hit("fixed.up")) {
          e.preventDefault();
          pane.up();
        } else if (hit("file.open")) {
          if (pane.selected()) {
            e.preventDefault();
            openSelected(pane);
          }
        } else if (e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey && e.key === "ArrowDown") {
          // Finder 习惯：⌘↓ 打开选中项（目录进入，文件 QuickLook）。
          if (pane.selected()) {
            e.preventDefault();
            openSelected(pane);
          }
        } else if (hit("file.info")) {
          e.preventDefault();
          pane.setInfoOpen(true);
        } else if (hit("file.new")) {
          e.preventDefault();
          void pane.createFilePrompt(".txt");
        } else if (hit("file.newFolder")) {
          e.preventDefault();
          void createFolderPrompt(pane);
        } else if (hit("file.copyPath")) {
          e.preventDefault();
          const paths = pane.selectedPaths();
          const home = pane.homePath();
          const text =
            paths.length > 0
              ? paths.map((target) => realPath(target, home)).join("\n")
              : realPath(pane.path(), home);
          void navigator.clipboard?.writeText(text).catch(() => undefined);
        } else if (hit("file.undo")) {
          e.preventDefault();
          void pane.undoLast();
        } else if (hit("file.batchRename")) {
          e.preventDefault();
          pane.batchRenameSelected();
        } else if (hit("fixed.rename")) {
          if (pane.selectedPaths().length > 0) {
            e.preventDefault();
            pane.renameSelected();
          }
        } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
          if (e.metaKey || e.ctrlKey || e.altKey) return;
          e.preventDefault();
          pane.moveSelection(e.key === "ArrowDown" ? 1 : -1, e.shiftKey);
        } else if ((e.key === "ArrowLeft" || e.key === "ArrowRight") && pane.viewMode() === "grid") {
          if (e.metaKey || e.ctrlKey || e.altKey) return;
          e.preventDefault();
          pane.moveSelection(e.key === "ArrowRight" ? 1 : -1, e.shiftKey);
        } else if (e.key === "PageDown" || e.key === "PageUp") {
          if (e.metaKey || e.ctrlKey || e.altKey) return;
          e.preventDefault();
          pane.moveSelectionPage(e.key === "PageDown" ? 1 : -1, e.shiftKey, activePageStep(pane));
        } else if (e.key === "Home" || e.key === "End") {
          if (e.metaKey || e.ctrlKey || e.altKey) return;
          e.preventDefault();
          pane.moveSelectionToEdge(e.key === "Home" ? "first" : "last", e.shiftKey);
        } else if (hit("fixed.preview")) {
          const entry = pane.selected();
          if (entry && entry.kind !== "directory" && pane.selectedPaths().length === 1) {
            e.preventDefault();
            pane.togglePreview();
          }
        }
      }
    };
    const onMouseUp = (e: MouseEvent) => {
      if (e.button === 3) {
        e.preventDefault();
        activeState().back();
      } else if (e.button === 4) {
        e.preventDefault();
        activeState().forward();
      }
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("mouseup", onMouseUp);
    onCleanup(() => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("mouseup", onMouseUp);
    });
  });

  return (
    <div class="shell">
      <TitleBar
        paneLayout={paneLayout()}
        onPaneLayout={changePaneLayout}
        onOpenTasks={() => setTasksOpen((open) => !open)}
        tasksOpen={tasksOpen()}
        activeTaskCount={activeTaskCount()}
      />
      <div class="shell-body">
        <Sidebar
          snapshot={visibleSidebar()}
          currentPath={activeState().path()}
          pins={pins()}
          onOpen={(target) => void activeState().open(target)}
          onPinsChange={setPins}
          onOpenSettings={() => setSettingsOpen(true)}
          onOpenNetwork={() => setNetworkOpen(true)}
          onOpenTools={() => setToolsOpen(true)}
          onEmptyTrash={() => void activeState().emptyTrash()}
          onVolumesChanged={() => void sidebarSnapshot().then(setSidebar).catch(() => undefined)}
        />
        <main class="app">
          <PaneLayoutGrid
            layout={paneLayout()}
            activeIndex={activePane()}
            renderPane={(index) => (
              <PaneView
                state={panes[panePoolIndex(paneOrder(), index)]}
                active={activePane() === index}
                multi={paneCount() > 1}
                onActivate={() => setActivePane(index)}
              />
            )}
          />
        </main>
      </div>
      <SearchOverlay
        open={searchOpen()}
        initialScope={searchScope()}
        currentPath={activeState().path()}
        onClose={() => setSearchOpen(false)}
        onOpenDirectory={(target) => void activeState().open(target)}
      />
      <ToolsView open={toolsOpen()} currentPath={activeState().path()} onClose={() => setToolsOpen(false)} />
      <TaskPanel
        open={tasksOpen()}
        tasks={tasks()}
        onClose={() => setTasksOpen(false)}
        onRefresh={refreshTasks}
      />
      <DeliveryView
        open={deliveryOpen()}
        currentPath={activeState().path()}
        onClose={() => setDeliveryOpen(false)}
        onOpenDirectory={(target) => {
          setDeliveryOpen(false);
          void activeState().open(target);
        }}
      />
      <NetworkView
        open={networkOpen()}
        onClose={() => setNetworkOpen(false)}
        onOpenDirectory={(target) => {
          setNetworkOpen(false);
          void activeState().open(target);
        }}
      />
      <SettingsView
        open={settingsOpen()}
        onClose={() => setSettingsOpen(false)}
        onDefaultsChange={handleDefaultsChange}
        onBehaviorChange={handleBehaviorChange}
        onSidebarChange={handleSidebarChange}
        onShortcutsChange={applyShortcuts}
      />
      <PromptDialog
        open={newFolderPane() !== undefined}
        title={t("tasks.literal.032")}
        initialValue=""
        onConfirm={(name) => {
          const pane = newFolderPane();
          setNewFolderPane(undefined);
          if (pane) void createFolderNow(pane, name);
        }}
        onCancel={() => setNewFolderPane(undefined)}
      />
    </div>
  );
}

/** 解析默认打开地址：空值 ~/Downloads，~ 展开为 home，目录不存在回退 home。 */
async function resolveStartPath(raw: string | null): Promise<string> {
  let home = "/Users";
  try {
    const { homeDir } = await import("@tauri-apps/api/path");
    home = normalizePath(await homeDir());
  } catch {
    // 取不到 home 时沿用兜底目录。
  }
  return resolveDefaultStartPath(raw, home, async (target) => {
    await listDir(target, { limit: 1 });
    return true;
  });
}

function loadSidebarPins(): string[] {
  try {
    return loadPrefs(localStorage.getItem(SIDEBAR_KEY)).pins;
  } catch {
    return [];
  }
}

function openSelected(pane: ReturnType<typeof createPaneState>) {
  const entry = pane.selected();
  if (!entry) return;
  if (entry.kind === "directory") pane.openEntry(entry);
  else void quicklookOpen(entry.path).catch(() => undefined);
}

/** 当前视图一页的条目数：按可视高度与缩放后的行高/单元格尺寸计算。 */
function activePageStep(pane: ReturnType<typeof createPaneState>): number {
  const viewport = document.querySelector<HTMLElement>(
    ".pane.active .file-list, .pane.active .icon-grid, .pane.active .tree-view",
  );
  const height = viewport?.clientHeight || 600;
  const scale = pane.viewScale();
  if (pane.viewMode() === "grid") {
    const cellWidth = Math.max(1, Math.round(120 * scale));
    const width = viewport?.clientWidth || 960;
    return pageStep(height, Math.round(120 * scale), Math.floor(width / cellWidth));
  }
  const rowHeight = pane.viewMode() === "tree" ? 26 * scale : 30 * scale;
  return pageStep(height, rowHeight);
}
