import { createEffect, createMemo, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { t } from "../../i18n";
import { PromptDialog } from "../../components/dialogs/PromptDialog";
import { Modal } from "../../components/dialogs/Modal";
import { ContextMenu, type ContextMenuItem } from "../../components/context-menu/ContextMenu";
import { GLYPHS } from "../../components/icon/Icon";
import { NativeFolderIcon } from "../../components/icon/NativeFolderIcon";
import { Select } from "../../components/select/Select";
import type { DiskInfo, FavoriteFolder, FileEntry, SidebarItem, SidebarSnapshot, Tag } from "../../lib/ipc";
import {
  createTag,
  diskEject,
  diskList,
  errorText,
  getSetting,
  listDir,
  listFavoriteFolders,
  listTags,
  pathsForTag,
  quicklookOpen,
  revealInFinder,
  runHomeScript,
  searchFiles,
  setSetting,
} from "../../lib/ipc";
import { formatDriveSize } from "../panes/status";
import {
  allModulesHidden,
  basename,
  buildFrequentFolders,
  DEFAULT_HOME_PREFS,
  filterInboxPaths,
  formatAddedTime,
  formatParentPath,
  HOME_SECTIONS_KEY,
  isModuleVisible,
  parentDirectory,
  parseHomePrefs,
  serializeHomePrefs,
  toggleHomeModule,
  withCollectionViewMode,
  type CollectionViewMode,
  type HomeModuleId,
  type HomePrefs,
  type InboxFilter,
} from "./home-model";

import {
  commandsForPath,
  HOME_SCRIPT_COMMANDS_KEY,
  isScriptPath,
  MAX_SCRIPT_COMMANDS,
  MAX_SCRIPT_COMMAND,
  MAX_SCRIPT_NAME,
  newScriptCommand,
  parseScriptCommands,
  saveScriptCommands,
  SCRIPT_SHELLS,
  serializeScriptCommands,
  type HomeScriptCommand,
  type HomeScriptMenuIcon,
  type ScriptCommandError,
  type ScriptCommandMap,
} from "./home-scripts";

import { HOME_PATH } from "../toolbar/path";

export { HOME_PATH };

const MODULE_LABELS: { id: HomeModuleId; labelKey: string }[] = [
  { id: "storage", labelKey: "home.section.storage" },
  { id: "workspaces", labelKey: "home.section.workspaces" },
  { id: "inbox", labelKey: "home.section.inbox" },
  { id: "collections", labelKey: "home.section.collections" },
];

const ALL_COLLECTION = "__all__";
const FAVORITE_COLLECTION = "__favorites__";
const COLLECTION_PAGE_SIZE = 24;

type Props = {
  sidebar?: SidebarSnapshot;
  recent: string[];
  pins?: string[];
  onOpenPath: (path: string) => void;
  onOpenFile?: (path: string) => void;
  onOpenTools: () => void;
};

type Suggestion = {
  key: string;
  title: string;
  subtitle: string;
  path: string;
  kind: "path" | "file" | "search";
};

type CollectionRow = {
  path: string;
  name: string;
  subtitle: string;
  isDirectory: boolean;
  size: number;
  modifiedMs: number | null;
  tags: Tag[];
};

function Glyph(props: { name: string; size?: number }) {
  return (
    <svg
      class="home-glyph"
      width={props.size ?? 16}
      height={props.size ?? 16}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.8"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d={GLYPHS[props.name] ?? GLYPHS["file-text"]} />
    </svg>
  );
}

/** 工作台首页：搜索与建议、可自定义的存储 / 常用目录 / 收件箱 / 收藏模块。 */
export function HomeView(props: Props) {
  const [prefs, setPrefs] = createSignal<HomePrefs>(DEFAULT_HOME_PREFS);
  const [disks, setDisks] = createSignal<DiskInfo[]>([]);
  const [tags, setTags] = createSignal<Tag[]>([]);
  const [tagPaths, setTagPaths] = createSignal<Record<string, string[]>>({});
  const [favorites, setFavorites] = createSignal<FavoriteFolder[]>([]);
  const [entries, setEntries] = createSignal<Record<string, FileEntry>>({});
  const [status, setStatus] = createSignal<string>();
  const [customizeOpen, setCustomizeOpen] = createSignal(false);
  const [searchOpen, setSearchOpen] = createSignal(false);
  const [query, setQuery] = createSignal("");
  const [activeSuggestion, setActiveSuggestion] = createSignal(-1);
  const [searchHits, setSearchHits] = createSignal<Suggestion[]>([]);
  const [inboxFilter, setInboxFilter] = createSignal<InboxFilter>("all");
  const [collectionKey, setCollectionKey] = createSignal(ALL_COLLECTION);
  const [collectionLimit, setCollectionLimit] = createSignal(COLLECTION_PAGE_SIZE);
  const [newTagOpen, setNewTagOpen] = createSignal(false);
  const [scriptMap, setScriptMap] = createSignal<ScriptCommandMap>({});
  const [scriptMenu, setScriptMenu] = createSignal<{ x: number; y: number; path: string }>();
  const [scriptDialogPath, setScriptDialogPath] = createSignal<string>();

  let rootRef: HTMLDivElement | undefined;
  let searchRef: HTMLDivElement | undefined;
  let customizeRef: HTMLDivElement | undefined;
  let inputRef: HTMLInputElement | undefined;
  let searchTimer: number | undefined;
  let searchSeq = 0;
  const attemptedParents = new Set<string>();

  const savePrefs = (next: HomePrefs) => {
    setPrefs(next);
    void setSetting(HOME_SECTIONS_KEY, serializeHomePrefs(next)).catch((err) => setStatus(errorText(err)));
  };

  const toggleModule = (id: HomeModuleId) => savePrefs(toggleHomeModule(prefs(), id));

  async function refreshDisks() {
    try {
      const list = await diskList();
      setDisks(list.filter((disk) => disk.path).slice(0, 6));
    } catch (err) {
      setStatus(errorText(err));
    }
  }

  async function refreshTags() {
    try {
      const list = await listTags();
      setTags(list);
      const pairs = await Promise.all(
        list.map(async (tag) => [tag.id, await pathsForTag(tag.id).catch(() => [] as string[])] as const),
      );
      setTagPaths(Object.fromEntries(pairs));
    } catch (err) {
      setStatus(errorText(err));
    }
  }

  /** 通过父目录 listDir 解析条目的类型、大小与修改时间，已尝试过的目录不重复请求。 */
  async function ensureEntries(paths: readonly string[]) {
    const current = entries();
    const missing = [...new Set(paths)].filter((path) => path && !(path in current));
    const parents = [...new Set(missing.map(parentDirectory))].filter((parent) => !attemptedParents.has(parent));
    if (parents.length === 0) return;
    for (const parent of parents) attemptedParents.add(parent);
    const loaded: Record<string, FileEntry> = {};
    await Promise.all(
      parents.map(async (parent) => {
        try {
          const res = await listDir(parent);
          for (const entry of res.entries) loaded[entry.path] = entry;
        } catch {
          // 目录不可访问或已删除时退回路径展示
        }
      }),
    );
    const fresh = Object.entries(loaded).some(([path]) => !(path in entries()));
    if (fresh) setEntries((prev) => ({ ...prev, ...loaded }));
  }

  const homeDir = createMemo(() => {
    const snapshot = props.sidebar;
    if (!snapshot) return "";
    for (const section of snapshot.sections) {
      for (const item of section.items) {
        if (item.kind === "home" && item.path) return item.path;
      }
    }
    for (const section of snapshot.sections) {
      for (const item of section.items) {
        if (item.label === "sidebar.home" && item.path) return item.path;
      }
    }
    return "";
  });

  const sidebarFavoritePaths = createMemo(() => {
    const section = props.sidebar?.sections.find((item) => item.kind === "favorites");
    return (section?.items ?? [])
      .filter((item: SidebarItem) => Boolean(item.path) && item.kind !== "workbench" && item.kind !== "trash")
      .map((item: SidebarItem) => item.path as string);
  });

  const favoriteFolderPaths = createMemo(() =>
    favorites()
      .map((folder) => folder.path)
      .filter((path): path is string => Boolean(path)),
  );

  const workspaceItems = createMemo(() => {
    const excluded = new Set([HOME_PATH, "/.Trash"]);
    const paths = buildFrequentFolders(
      [props.recent, props.pins ?? [], favoriteFolderPaths()],
      excluded,
      5,
    );
    const map = entries();
    return paths.map((path) => ({
      path,
      name: map[path]?.name ?? basename(path),
      subtitle: formatParentPath(path, homeDir()),
      modifiedMs: map[path]?.modifiedMs ?? null,
    }));
  });

  const inboxItems = createMemo(() => {
    const map = entries();
    return filterInboxPaths(props.recent, inboxFilter())
      .slice(0, 5)
      .map((path) => {
        const entry = map[path];
        return {
          path,
          name: entry?.name ?? basename(path),
          subtitle: formatParentPath(path, homeDir()),
          isDirectory: entry ? entry.kind === "directory" : true,
          modifiedMs: entry?.modifiedMs ?? null,
        };
      });
  });

  const allCollectionPaths = createMemo(() => {
    const seen = new Set<string>();
    const result: string[] = [];
    const add = (path: string | null | undefined) => {
      if (!path || seen.has(path)) return;
      seen.add(path);
      result.push(path);
    };
    for (const tag of tags()) for (const path of tagPaths()[tag.id] ?? []) add(path);
    for (const folder of favorites()) add(folder.path);
    return result;
  });

  const activeTag = createMemo(() => tags().find((tag) => tag.id === collectionKey()));

  const activeCollectionPaths = createMemo(() => {
    const key = collectionKey();
    if (key === ALL_COLLECTION) return allCollectionPaths();
    if (key === FAVORITE_COLLECTION) return favoriteFolderPaths();
    return tagPaths()[key] ?? [];
  });

  const tagByPath = createMemo(() => {
    const map = new Map<string, Tag[]>();
    for (const tag of tags()) {
      for (const path of tagPaths()[tag.id] ?? []) {
        const list = map.get(path) ?? [];
        list.push(tag);
        map.set(path, list);
      }
    }
    return map;
  });

  const favoriteNameByPath = createMemo(() => {
    const map = new Map<string, string>();
    for (const folder of favorites()) {
      if (folder.path) map.set(folder.path, folder.name);
    }
    return map;
  });

  const allCollectionRows = createMemo<CollectionRow[]>(() => {
    const map = entries();
    const favNames = favoriteNameByPath();
    const tagMap = tagByPath();
    return activeCollectionPaths()
      .map((path) => {
        const entry = map[path];
        return {
          path,
          name: favNames.get(path) ?? entry?.name ?? basename(path),
          subtitle: formatParentPath(path, homeDir()),
          isDirectory: entry ? entry.kind === "directory" : true,
          size: entry?.size ?? 0,
          modifiedMs: entry?.modifiedMs ?? null,
          tags: tagMap.get(path) ?? [],
        };
      })
      .sort((a, b) => a.name.localeCompare(b.name) || a.path.localeCompare(b.path));
  });

  const collectionRows = createMemo(() => allCollectionRows().slice(0, collectionLimit()));
  const remainingCollections = () => Math.max(0, allCollectionRows().length - collectionRows().length);

  const tagPills = createMemo(() => {
    const pills: { key: string; label: string; count: number; color?: string }[] = [
      { key: ALL_COLLECTION, label: t("home.collections.all"), count: allCollectionPaths().length },
    ];
    if (favorites().length > 0) {
      pills.push({
        key: FAVORITE_COLLECTION,
        label: t("sidebar.favorites"),
        count: favoriteFolderPaths().length,
      });
    }
    for (const tag of tags()) {
      pills.push({
        key: tag.id,
        label: tag.name,
        count: (tagPaths()[tag.id] ?? []).length,
        color: tag.color,
      });
    }
    return pills;
  });

  const emptyCollectionText = () => {
    const tag = activeTag();
    return tag ? t("home.empty.tag_folder", tag.name) : t("home.empty.collections");
  };

  const localSuggestions = createMemo<Suggestion[]>(() => {
    const q = query().trim().toLowerCase();
    const seen = new Set<string>();
    const out: Suggestion[] = [];
    const addPath = (path: string | null | undefined) => {
      if (!path || seen.has(path)) return;
      seen.add(path);
      const title = basename(path);
      if (q && !path.toLowerCase().includes(q) && !title.toLowerCase().includes(q)) return;
      out.push({
        key: `path:${path}`,
        title,
        subtitle: formatParentPath(path, homeDir()),
        path,
        kind: "path",
      });
    };
    for (const path of props.recent) addPath(path);
    for (const path of props.pins ?? []) addPath(path);
    for (const path of favoriteFolderPaths()) addPath(path);
    for (const path of sidebarFavoritePaths()) addPath(path);
    return out.slice(0, q ? 6 : 8);
  });

  const suggestions = createMemo<Suggestion[]>(() => {
    const local = localSuggestions();
    if (!query().trim()) return local;
    const seen = new Set(local.map((item) => item.path));
    const remote = searchHits().filter((hit) => !seen.has(hit.path));
    return [...local, ...remote].slice(0, 10);
  });

  const executeSuggestion = (suggestion: Suggestion) => {
    setSearchOpen(false);
    setActiveSuggestion(-1);
    if (suggestion.kind === "search") {
      props.onOpenPath(parentDirectory(suggestion.path));
    } else if (suggestion.kind === "file") {
      (props.onOpenFile ?? props.onOpenPath)(suggestion.path);
    } else {
      props.onOpenPath(suggestion.path);
    }
  };

  const looksLikePath = (value: string) => value.startsWith("/") || value.startsWith("~/");
  const expandPath = (value: string) => {
    if (value.startsWith("~") && homeDir()) return `${homeDir()}${value.slice(1)}`;
    return value;
  };

  async function submitSearch() {
    const value = query().trim();
    if (!value) return;
    const list = suggestions();
    const chosen = list[activeSuggestion() >= 0 ? activeSuggestion() : 0];
    if (chosen) {
      executeSuggestion(chosen);
      return;
    }
    if (looksLikePath(value)) {
      executeSuggestion({ key: `path:${value}`, title: "", subtitle: "", path: expandPath(value), kind: "path" });
      return;
    }
    try {
      const hits = await searchFiles(value, { limit: 8 });
      const first = hits[0];
      if (first) {
        executeSuggestion({
          key: `search:${first.path}`,
          title: first.name || basename(first.path),
          subtitle: formatParentPath(first.path, homeDir()),
          path: first.path,
          kind: "search",
        });
      } else {
        setSearchOpen(false);
      }
    } catch (err) {
      setStatus(errorText(err));
    }
  }

  const clearSearch = () => {
    setQuery("");
    setSearchHits([]);
    setSearchOpen(false);
    setActiveSuggestion(-1);
    inputRef?.focus();
  };

  const onSearchKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      setSearchOpen(false);
      setActiveSuggestion(-1);
      event.preventDefault();
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const list = suggestions();
      if (list.length === 0) return;
      event.preventDefault();
      const current = activeSuggestion();
      const delta = event.key === "ArrowDown" ? 1 : -1;
      const next = current < 0 ? (delta > 0 ? 0 : list.length - 1) : (current + delta + list.length) % list.length;
      setActiveSuggestion(next);
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      void submitSearch();
    }
  };

  const openItem = (item: { path: string; isDirectory: boolean }) => {
    if (item.isDirectory) {
      props.onOpenPath(item.path);
    } else {
      (props.onOpenFile ?? props.onOpenPath)(item.path);
    }
  };

  const reveal = (path: string) => {
    void revealInFinder([path]).catch((err) => setStatus(errorText(err)));
  };

  const preview = (path: string) => {
    void quicklookOpen(path).catch((err) => setStatus(errorText(err)));
  };

  const ejectDisk = async (disk: DiskInfo) => {
    try {
      await diskEject(disk.path);
      await refreshDisks();
    } catch {
      setStatus(t("home.disk.eject_failed", disk.name));
    }
  };

  const createNewTag = async (name: string) => {
    setNewTagOpen(false);
    try {
      await createTag(name, null);
      await refreshTags();
    } catch (err) {
      setStatus(errorText(err));
    }
  };

  const selectCollection = (key: string) => {
    setCollectionKey(key);
    setCollectionLimit(COLLECTION_PAGE_SIZE);
  };

  const setCollectionView = (mode: CollectionViewMode) => savePrefs(withCollectionViewMode(prefs(), mode));

  const timeText = (ms: number | null | undefined): string => {
    const rel = formatAddedTime(ms, Date.now());
    if (rel.kind === "key") return t(rel.key, ...rel.args);
    if (rel.kind === "text") return rel.text;
    return "";
  };

  const diskUsedPercent = (disk: DiskInfo): number => {
    const raw =
      disk.usedPercent ?? (disk.totalBytes > 0 ? ((disk.totalBytes - disk.freeBytes) / disk.totalBytes) * 100 : 0);
    return Math.max(0, Math.min(100, Number.isFinite(raw) ? raw : 0));
  };

  const diskSubtitle = (disk: DiskInfo): string => {
    const kind = disk.isDiskImage
      ? t("home.disk.kind_image")
      : disk.isExternal
        ? t("home.disk.kind_external")
        : t("home.disk.kind_internal");
    return disk.format ? `${kind} · ${disk.format.toUpperCase()}` : kind;
  };

  const onDocPointerDown = (event: PointerEvent) => {
    const target = event.target as Node | null;
    if (!target) return;
    if (searchRef && !searchRef.contains(target)) setSearchOpen(false);
    if (customizeRef && !customizeRef.contains(target)) setCustomizeOpen(false);
  };

  const scriptCommands = (path: string) => commandsForPath(scriptMap(), path);

  const scriptErrorText = (error: ScriptCommandError): string => {
    switch (error) {
      case "invalid_name":
        return t("home.script.error.name");
      case "invalid_command":
        return t("home.script.error.command");
      case "invalid_shell":
        return t("home.script.error.shell");
      case "too_many":
        return t("home.script.error.too_many");
      case "duplicate_name":
        return t("home.script.error.duplicate_name");
      default:
        return t("home.script.error.duplicate_id");
    }
  };

  async function runScriptCommand(path: string, command: HomeScriptCommand) {
    try {
      await runHomeScript(path, command.name, command.command, command.shell, command.workingDirectory);
      setStatus(t("home.script.started", command.name));
    } catch (err) {
      setStatus(errorText(err));
    }
  }

  function saveScriptDialog(path: string, commands: HomeScriptCommand[]): string | undefined {
    const result = saveScriptCommands(scriptMap(), path, commands);
    if (result.error) return scriptErrorText(result.error);
    setScriptMap(result.map);
    void setSetting(HOME_SCRIPT_COMMANDS_KEY, serializeScriptCommands(result.map)).catch((err) => setStatus(errorText(err)));
    setStatus(t("home.script.saved"));
    return undefined;
  }

  function openScriptMenu(event: MouseEvent, path: string, isDirectory: boolean) {
    if (isDirectory || !path.startsWith("/")) return;
    const commands = scriptCommands(path);
    if (!isScriptPath(path) && commands.length === 0) return;
    event.preventDefault();
    event.stopPropagation();
    setScriptMenu({ x: event.clientX, y: event.clientY, path });
  }

  function scriptMenuItems(path: string): ContextMenuItem[] {
    const commands = scriptCommands(path);
    const items: ContextMenuItem[] = [];
    if (commands.length > 0) {
      items.push({
        label: t("home.script.run_commands"),
        submenu: commands.map((command) => ({
          label: command.name,
          onSelect: () => void runScriptCommand(path, command),
        })),
      });
    }
    items.push({
      label: t("home.script.edit"),
      onSelect: () => setScriptDialogPath(path),
    });
    return items;
  }

  onMount(() => {
    void getSetting(HOME_SCRIPT_COMMANDS_KEY)
      .then((raw) => setScriptMap(parseScriptCommands(raw)))
      .catch(() => undefined);
    void getSetting(HOME_SECTIONS_KEY)
      .then((raw) => setPrefs(parseHomePrefs(raw)))
      .catch(() => undefined);
    void refreshDisks();
    void refreshTags();
    void listFavoriteFolders()
      .then(setFavorites)
      .catch(() => undefined);
    document.addEventListener("pointerdown", onDocPointerDown);
  });

  onCleanup(() => {
    document.removeEventListener("pointerdown", onDocPointerDown);
    if (searchTimer) clearTimeout(searchTimer);
  });

  createEffect(() => {
    const paths = [...props.recent, ...allCollectionPaths()];
    void ensureEntries(paths);
  });

  createEffect(() => {
    const key = collectionKey();
    if (key !== ALL_COLLECTION && key !== FAVORITE_COLLECTION && !tags().some((tag) => tag.id === key)) {
      setCollectionKey(ALL_COLLECTION);
    }
  });

  createEffect(() => {
    query();
    setActiveSuggestion(-1);
  });

  createEffect(() => {
    const value = query().trim();
    if (searchTimer) clearTimeout(searchTimer);
    if (!value || !searchOpen()) {
      setSearchHits([]);
      return;
    }
    const seq = ++searchSeq;
    searchTimer = window.setTimeout(() => {
      void searchFiles(value, { limit: 8 })
        .then((hits) => {
          if (seq !== searchSeq) return;
          setSearchHits(
            hits.map((hit) => ({
              key: `search:${hit.path}`,
              title: hit.name || basename(hit.path),
              subtitle: formatParentPath(hit.path, homeDir()),
              path: hit.path,
              kind: "search" as const,
            })),
          );
        })
        .catch(() => {
          if (seq === searchSeq) setSearchHits([]);
        });
    }, 150);
  });

  return (
    <div class="home-root" ref={rootRef}>
      <header class="home-header">
        <div class="home-header-actions">
          <div class="home-search" ref={searchRef}>
            <span class="home-search-icon">
              <Glyph name="search" size={16} />
            </span>
            <input
              ref={inputRef}
              class="home-search-input"
              value={query()}
              placeholder={t("home.search.placeholder")}
              aria-label={t("ui.564")}
              onInput={(event) => {
                setQuery(event.currentTarget.value);
                setSearchOpen(true);
                setActiveSuggestion(-1);
              }}
              onFocus={() => setSearchOpen(true)}
              onKeyDown={onSearchKeyDown}
            />
            <Show
              when={query().length > 0}
              fallback={<span class="home-kbd-badge">⌘K</span>}
            >
              <button
                class="home-icon-btn home-search-clear"
                title={t("home.search.clear")}
                aria-label={t("home.search.clear")}
                onClick={clearSearch}
              >
                <Glyph name="close" size={10} />
              </button>
            </Show>
            <Show when={searchOpen() && suggestions().length > 0}>
              <div class="home-search-popup" role="listbox">
                <For each={suggestions()}>
                  {(suggestion, index) => (
                    <button
                      class="home-suggestion"
                      classList={{ active: index() === activeSuggestion() }}
                      role="option"
                      aria-selected={index() === activeSuggestion()}
                      onMouseEnter={() => setActiveSuggestion(index())}
                      onClick={() => executeSuggestion(suggestion)}
                    >
                      <span class="home-suggestion-icon">
                        <Show
                          when={suggestion.kind !== "search"}
                          fallback={<Glyph name="file" size={15} />}
                        >
                          <NativeFolderIcon path={suggestion.path} size={15} />
                        </Show>
                      </span>
                      <span class="home-suggestion-text">
                        <span class="home-suggestion-title">{suggestion.title}</span>
                        <span class="home-suggestion-subtitle">{suggestion.subtitle}</span>
                      </span>
                    </button>
                  )}
                </For>
              </div>
            </Show>
          </div>
          <div class="home-customize-anchor" ref={customizeRef}>
            <button
              class="home-ghost-btn"
              classList={{ active: customizeOpen() }}
              title={t("home.customize.tooltip")}
              aria-label={t("home.customize")}
              onClick={() => setCustomizeOpen((open) => !open)}
            >
              <Glyph name="settings" size={14} />
              <span>{t("home.customize")}</span>
            </button>
            <Show when={customizeOpen()}>
              <div class="home-customize-popup" role="dialog" aria-label={t("home.customize.title")}>
                <div class="home-customize-title">{t("home.customize.title")}</div>
                <For each={MODULE_LABELS}>
                  {(module) => (
                    <label class="home-customize-row">
                      <span>{t(module.labelKey)}</span>
                      <input
                        class="settings-toggle"
                        type="checkbox"
                        role="switch"
                        aria-label={t(module.labelKey)}
                        checked={isModuleVisible(prefs(), module.id)}
                        onChange={() => toggleModule(module.id)}
                      />
                    </label>
                  )}
                </For>
              </div>
            </Show>
          </div>
        </div>
      </header>

      <div class="home-dashboard">
        <Show when={status()}>{(message) => <p class="home-status">{message()}</p>}</Show>

        <Show when={prefs().showStorage && disks().length > 0}>
          <section class="home-section">
            <header class="home-section-head">
              <h3 class="home-section-title">{t("home.section.storage")}</h3>
              <button class="home-link-btn" onClick={props.onOpenTools}>
                {t("home.action.disk_management")}
              </button>
            </header>
            <div class="home-storage-grid">
              <For each={disks()}>
                {(disk) => (
                  <div
                    class="home-disk-card"
                    role="button"
                    tabIndex={0}
                    title={disk.path}
                    onClick={() => props.onOpenPath(disk.path)}
                    onKeyDown={(event) => {
                      if (event.key === "Enter" || event.key === " ") {
                        event.preventDefault();
                        props.onOpenPath(disk.path);
                      }
                    }}
                  >
                    <div class="home-disk-top">
                      <span class="home-disk-icon">
                        <Glyph name="disk" size={16} />
                      </span>
                      <span class="home-disk-titles">
                        <span class="home-disk-name">{disk.name || disk.path}</span>
                        <span class="home-disk-subtitle">{diskSubtitle(disk)}</span>
                      </span>
                      <Show when={disk.canEject}>
                        <button
                          class="home-icon-btn home-disk-eject"
                          title={t("home.disk.eject_tooltip", disk.name)}
                          aria-label={t("home.disk.eject_tooltip", disk.name)}
                          onClick={(event) => {
                            event.stopPropagation();
                            void ejectDisk(disk);
                          }}
                        >
                          <Glyph name="eject" size={12} />
                        </button>
                      </Show>
                    </div>
                    <Show when={disk.totalBytes > 0}>
                      <div class="home-disk-meter-track">
                        <div
                          class="home-disk-meter-fill"
                          classList={{ warn: diskUsedPercent(disk) >= 75 }}
                          style={{ width: `${diskUsedPercent(disk)}%` }}
                        />
                      </div>
                      <div class="home-disk-meta">
                        <span>{t("home.disk.free", formatDriveSize(disk.freeBytes))}</span>
                        <span>
                          {t(
                            "home.disk.used_of",
                            formatDriveSize(Math.max(0, disk.totalBytes - disk.freeBytes)),
                            formatDriveSize(disk.totalBytes),
                          )}
                        </span>
                      </div>
                    </Show>
                  </div>
                )}
              </For>
            </div>
          </section>
        </Show>

        <Show when={prefs().showWorkspaces || prefs().showInbox}>
          <div class="home-bento">
            <Show when={prefs().showWorkspaces}>
              <section class="home-bento-section">
                <header class="home-section-head">
                  <h3 class="home-section-title">{t("home.section.frequent_folders")}</h3>
                  <button class="home-link-btn" onClick={props.onOpenTools}>
                    {t("home.action.workgroups")}
                  </button>
                </header>
                <div class="home-card-surface">
                  <Show
                    when={workspaceItems().length > 0}
                    fallback={<p class="home-empty">{t("home.empty.workspaces")}</p>}
                  >
                    <div class="home-list">
                      <For each={workspaceItems()}>
                        {(item) => (
                          <div class="home-row">
                            <button
                              class="home-row-hit"
                              title={item.path}
                              onClick={() => props.onOpenPath(item.path)}
                            >
                              <span class="home-row-icon">
                                <NativeFolderIcon path={item.path} size={20} modifiedMs={item.modifiedMs} />
                              </span>
                              <span class="home-row-labels">
                                <span class="home-row-name">{item.name}</span>
                                <span class="home-row-path">{item.subtitle}</span>
                              </span>
                            </button>
                            <div class="home-row-right">
                              <div class="home-row-actions">
                                <button
                                  class="home-icon-btn"
                                  title={t("home.action.locate")}
                                  aria-label={t("home.action.locate")}
                                  onClick={(event) => {
                                    event.stopPropagation();
                                    reveal(item.path);
                                  }}
                                >
                                  <Glyph name="locate" size={14} />
                                </button>
                              </div>
                            </div>
                          </div>
                        )}
                      </For>
                    </div>
                  </Show>
                </div>
              </section>
            </Show>

            <Show when={prefs().showInbox}>
              <section class="home-bento-section">
                <header class="home-section-head">
                  <h3 class="home-section-title">{t("home.section.inbox")}</h3>
                  <div class="home-segmented" role="group">
                    <button
                      class="home-seg-btn"
                      classList={{ active: inboxFilter() === "all" }}
                      onClick={() => setInboxFilter("all")}
                    >
                      {t("home.inbox.all")}
                    </button>
                    <button
                      class="home-seg-btn"
                      classList={{ active: inboxFilter() === "downloads" }}
                      onClick={() => setInboxFilter("downloads")}
                    >
                      {t("home.inbox.downloads")}
                    </button>
                    <button
                      class="home-seg-btn"
                      classList={{ active: inboxFilter() === "edited" }}
                      onClick={() => setInboxFilter("edited")}
                    >
                      {t("home.inbox.edited")}
                    </button>
                  </div>
                </header>
                <div class="home-card-surface">
                  <Show
                    when={inboxItems().length > 0}
                    fallback={<p class="home-empty">{t("home.empty.inbox")}</p>}
                  >
                    <div class="home-list">
                      <For each={inboxItems()}>
                        {(item) => (
                          <div
                            class="home-row"
                            onContextMenu={(event) => openScriptMenu(event, item.path, item.isDirectory)}
                          >
                            <button class="home-row-hit" title={item.path} onClick={() => openItem(item)}>
                              <span class="home-row-icon">
                                <Show
                                  when={item.isDirectory}
                                  fallback={<Glyph name="file" size={20} />}
                                >
                                  <NativeFolderIcon path={item.path} size={20} modifiedMs={item.modifiedMs} />
                                </Show>
                              </span>
                              <span class="home-row-labels">
                                <span class="home-row-name">{item.name}</span>
                                <span class="home-row-path">{item.subtitle}</span>
                              </span>
                            </button>
                            <div class="home-row-right">
                              <span class="home-row-meta">{timeText(item.modifiedMs)}</span>
                              <div class="home-row-actions">
                                <Show when={!item.isDirectory}>
                                  <button
                                    class="home-icon-btn"
                                    title={t("home.action.preview")}
                                    aria-label={t("home.action.preview")}
                                    onClick={(event) => {
                                      event.stopPropagation();
                                      preview(item.path);
                                    }}
                                  >
                                    <Glyph name="eye" size={14} />
                                  </button>
                                </Show>
                                <button
                                  class="home-icon-btn"
                                  title={t("home.action.locate")}
                                  aria-label={t("home.action.locate")}
                                  onClick={(event) => {
                                    event.stopPropagation();
                                    reveal(item.path);
                                  }}
                                >
                                  <Glyph name="locate" size={14} />
                                </button>
                              </div>
                            </div>
                          </div>
                        )}
                      </For>
                    </div>
                  </Show>
                </div>
              </section>
            </Show>
          </div>
        </Show>

        <Show when={prefs().showCollections}>
          <section class="home-section">
            <header class="home-section-head">
              <h3 class="home-section-title">{t("home.section.collections")}</h3>
              <div class="home-segmented" role="group">
                <button
                  class="home-seg-btn"
                  classList={{ active: prefs().collectionViewMode === "list" }}
                  onClick={() => setCollectionView("list")}
                >
                  {t("home.collections.view_list")}
                </button>
                <button
                  class="home-seg-btn"
                  classList={{ active: prefs().collectionViewMode === "grid" }}
                  onClick={() => setCollectionView("grid")}
                >
                  {t("home.collections.view_grid")}
                </button>
              </div>
            </header>
            <div class="home-card-surface">
              <div class="home-card-toolbar">
                <For each={tagPills()}>
                  {(pill) => (
                    <button
                      class="home-tag-pill"
                      classList={{ active: collectionKey() === pill.key }}
                      onClick={() => selectCollection(pill.key)}
                    >
                      <Show when={pill.color}>
                        <span class="home-tag-dot" style={{ background: pill.color }} />
                      </Show>
                      <span>{pill.label}</span>
                      <span class="home-tag-count">{pill.count}</span>
                    </button>
                  )}
                </For>
                <button class="home-tag-pill add" onClick={() => setNewTagOpen(true)}>
                  + {t("home.tag.new")}
                </button>
              </div>
              <Show
                when={collectionRows().length > 0}
                fallback={<p class="home-empty">{emptyCollectionText()}</p>}
              >
                <Show
                  when={prefs().collectionViewMode === "list"}
                  fallback={
                    <div class="home-collection-grid">
                      <For each={collectionRows()}>
                        {(item) => (
                          <button
                            class="home-grid-tile"
                            title={item.path}
                            onClick={() => openItem(item)}
                            onContextMenu={(event) => openScriptMenu(event, item.path, item.isDirectory)}
                          >
                            <span class="home-row-icon">
                              <Show
                                when={item.isDirectory}
                                fallback={<Glyph name="file" size={22} />}
                              >
                                <NativeFolderIcon path={item.path} size={22} modifiedMs={item.modifiedMs} />
                              </Show>
                            </span>
                            <span class="home-row-labels">
                              <span class="home-row-name">{item.name}</span>
                              <span class="home-row-path">{item.subtitle}</span>
                            </span>
                          </button>
                        )}
                      </For>
                    </div>
                  }
                >
                  <div class="home-list">
                    <For each={collectionRows()}>
                      {(item) => {
                        const meta = () => {
                          const parts: string[] = [];
                          if (!item.isDirectory && item.size > 0) parts.push(formatDriveSize(item.size));
                          const time = timeText(item.modifiedMs);
                          if (time) parts.push(time);
                          return parts.join(" · ");
                        };
                        return (
                          <div
                            class="home-row"
                            onContextMenu={(event) => openScriptMenu(event, item.path, item.isDirectory)}
                          >
                            <button class="home-row-hit" title={item.path} onClick={() => openItem(item)}>
                              <span class="home-row-icon">
                                <Show
                                  when={item.isDirectory}
                                  fallback={<Glyph name="file" size={20} />}
                                >
                                  <NativeFolderIcon path={item.path} size={20} modifiedMs={item.modifiedMs} />
                                </Show>
                              </span>
                              <span class="home-row-labels">
                                <span class="home-row-name">{item.name}</span>
                                <span class="home-row-path">{item.subtitle}</span>
                              </span>
                            </button>
                            <Show when={collectionKey() === ALL_COLLECTION && item.tags.length > 0}>
                              <div class="home-item-tags">
                                <For each={item.tags.slice(0, 2)}>
                                  {(tag) => (
                                    <span class="home-item-tag-chip">
                                      <Show when={tag.color}>
                                        <span class="home-tag-dot" style={{ background: tag.color }} />
                                      </Show>
                                      <span>{tag.name}</span>
                                    </span>
                                  )}
                                </For>
                              </div>
                            </Show>
                            <div class="home-row-right">
                              <span class="home-row-meta">{meta()}</span>
                              <div class="home-row-actions">
                                <Show when={!item.isDirectory}>
                                  <button
                                    class="home-icon-btn"
                                    title={t("home.action.preview")}
                                    aria-label={t("home.action.preview")}
                                    onClick={(event) => {
                                      event.stopPropagation();
                                      preview(item.path);
                                    }}
                                  >
                                    <Glyph name="eye" size={14} />
                                  </button>
                                </Show>
                                <button
                                  class="home-icon-btn"
                                  title={t("home.action.locate")}
                                  aria-label={t("home.action.locate")}
                                  onClick={(event) => {
                                    event.stopPropagation();
                                    reveal(item.path);
                                  }}
                                >
                                  <Glyph name="locate" size={14} />
                                </button>
                              </div>
                            </div>
                          </div>
                        );
                      }}
                    </For>
                  </div>
                </Show>
              </Show>
              <Show when={remainingCollections() > 0}>
                <div class="home-show-more">
                  <button
                    class="home-link-btn"
                    onClick={() => setCollectionLimit((limit) => limit + COLLECTION_PAGE_SIZE)}
                  >
                    {t("home.collections.show_more", remainingCollections())}
                  </button>
                </div>
              </Show>
            </div>
          </section>
        </Show>

        <Show when={allModulesHidden(prefs())}>
          <p class="home-empty home-all-hidden">{t("home.empty.all_hidden")}</p>
        </Show>
      </div>

      <PromptDialog
        open={newTagOpen()}
        title={t("home.tag.create_title")}
        confirmLabel={t("dialog.confirm")}
        onConfirm={(value) => void createNewTag(value)}
        onCancel={() => setNewTagOpen(false)}
      />

      <Show when={scriptMenu()}>
        {(menu) => (
          <ContextMenu
            x={menu().x}
            y={menu().y}
            items={scriptMenuItems(menu().path)}
            onClose={() => setScriptMenu(undefined)}
          />
        )}
      </Show>

      <Show when={scriptDialogPath()}>
        {(path) => (
          <ScriptCommandsDialog
            path={path()}
            commands={scriptCommands(path())}
            onSave={(commands) => saveScriptDialog(path(), commands)}
            onCancel={() => setScriptDialogPath(undefined)}
          />
        )}
      </Show>
    </div>
  );
}

const ICON_OPTIONS: { value: HomeScriptMenuIcon; labelKey: string }[] = [
  { value: "none", labelKey: "home.script.menu_icon.none" },
  { value: "start", labelKey: "home.script.menu_icon.start" },
  { value: "stop", labelKey: "home.script.menu_icon.stop" },
];

/** 脚本命令配置弹窗：每条命令包含名称、内容、Shell、工作目录与菜单图标。 */
function ScriptCommandsDialog(props: {
  path: string;
  commands: HomeScriptCommand[];
  onSave: (commands: HomeScriptCommand[]) => string | undefined;
  onCancel: () => void;
}) {
  const initial = props.commands.length > 0 ? props.commands : [newScriptCommand(props.path)];
  const [rows, setRows] = createSignal<HomeScriptCommand[]>(initial.map((row) => ({ ...row })));
  const [error, setError] = createSignal<string>();

  const patch = (index: number, change: Partial<HomeScriptCommand>) => {
    setRows((current) => current.map((row, i) => (i === index ? { ...row, ...change } : row)));
  };

  const addRow = () => {
    if (rows().length >= MAX_SCRIPT_COMMANDS) return;
    let number = rows().length + 1;
    let name = t("home.script.default_name", number);
    while (rows().some((row) => row.name.toLowerCase() === name.toLowerCase())) {
      number += 1;
      name = t("home.script.default_name", number);
    }
    setRows((current) => [...current, newScriptCommand(props.path, name)]);
  };

  const removeRow = (index: number) => setRows((current) => current.filter((_, i) => i !== index));

  const submit = () => {
    const message = props.onSave(rows());
    if (message) setError(message);
    else props.onCancel();
  };

  return (
    <Modal
      open
      wide
      title={t("home.script.title", basename(props.path))}
      onClose={props.onCancel}
      footer={
        <>
          <button class="btn" disabled={rows().length >= MAX_SCRIPT_COMMANDS} onClick={addRow}>
            {t("home.script.add")}
          </button>
          <span style={{ flex: "1" }} />
          <button class="btn" onClick={props.onCancel}>
            {t("settings.cancel")}
          </button>
          <button class="btn btn-primary" onClick={submit}>
            {t("home.script.save")}
          </button>
        </>
      }
    >
      <p class="home-script-hint">{t("home.script.hint")}</p>
      <div class="home-script-rows">
        <For each={rows()}>
          {(row, index) => (
            <div class="home-script-row">
              <div style={{ display: "flex", gap: "8px", "align-items": "center" }}>
                <Select
                  value={row.menuIcon}
                  options={ICON_OPTIONS.map((option) => ({ value: option.value, label: t(option.labelKey) }))}
                  onChange={(value) => patch(index(), { menuIcon: value as HomeScriptMenuIcon })}
                />
                <input
                  class="modal-input"
                  style={{ flex: "1" }}
                  value={row.name}
                  maxLength={MAX_SCRIPT_NAME}
                  placeholder={t("home.script.name")}
                  aria-label={t("home.script.name")}
                  onInput={(event) => patch(index(), { name: event.currentTarget.value })}
                />
                <button
                  class="btn"
                  title={t("home.script.remove")}
                  aria-label={t("home.script.remove")}
                  onClick={() => removeRow(index())}
                >
                  {t("home.script.remove")}
                </button>
              </div>
              <textarea
                class="modal-input home-script-command"
                value={row.command}
                maxLength={MAX_SCRIPT_COMMAND}
                placeholder={t("home.script.command")}
                aria-label={t("home.script.command")}
                onInput={(event) => patch(index(), { command: event.currentTarget.value })}
              />
              <div style={{ display: "flex", gap: "8px" }}>
                <Select
                  value={row.shell}
                  options={SCRIPT_SHELLS.map((shell) => ({ value: shell, label: shell }))}
                  onChange={(value) => patch(index(), { shell: value })}
                />
                <input
                  class="modal-input"
                  style={{ flex: "1" }}
                  value={row.workingDirectory}
                  placeholder={t("home.script.working_dir")}
                  aria-label={t("home.script.working_dir")}
                  onInput={(event) => patch(index(), { workingDirectory: event.currentTarget.value })}
                />
              </div>
            </div>
          )}
        </For>
      </div>
      <Show when={error()}>{(message) => <p class="home-status" role="alert">{message()}</p>}</Show>
    </Modal>
  );
}
