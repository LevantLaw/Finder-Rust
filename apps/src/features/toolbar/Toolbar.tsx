import { createSignal, For, Show } from "solid-js";
import { Icon } from "../../components/icon/Icon";
import { Tooltip } from "../../components/tooltip/Tooltip";
import { t } from "../../i18n";
import { listDir } from "../../lib/ipc";
import { breadcrumbSegments, displayPath, expandTilde, normalizePath, parentPath } from "./path";
import { TRASH_PATH } from "../trash/trash";
import { HOME_PATH } from "../home/HomeView";
import { buildSuggestions, type Suggestion } from "./omnibox";

import type { ViewMode } from "../../lib/session";
import type { GroupField, SortField, SortPriority, SortSettings } from "../file-list/sort";

export type ToolbarViewMode = ViewMode;

type Props = {
  path: string;
  canBack: boolean;
  canForward: boolean;
  viewMode: ToolbarViewMode;
  sort: SortSettings;
  recent: string[];
  pins: string[];
  infoOpen: boolean;
  previewOpen: boolean;
  shortcuts: Record<string, string>;
  onNavigate: (path: string) => void;
  onBack: () => void;
  onForward: () => void;
  onRefresh: () => void;
  onViewMode: (mode: ToolbarViewMode) => void;
  onSortChange: (patch: Partial<SortSettings>) => void;
  onResetDirectoryPrefs: () => void;
  onTogglePreview: () => void;
  onToggleInfo: () => void;
  trashActive?: boolean;
  onEmptyTrash?: () => void;
  homePath?: string;
};

// 视图顺序：网格、列表、树形、分栏、画廊。
const VIEWS: { mode: ToolbarViewMode; label: string; glyph: string }[] = [
  { mode: "grid", label: "toolbar.gridView", glyph: "grid" },
  { mode: "list", label: "toolbar.listView", glyph: "list" },
  { mode: "tree", label: "toolbar.treeView", glyph: "tree" },
  { mode: "columns", label: "toolbar.columnsView", glyph: "columns" },
  { mode: "gallery", label: "toolbar.galleryView", glyph: "gallery" },
];

const SORT_FIELD_OPTIONS: { value: SortField; label: string }[] = [
  { value: "name", label: "ui.010" },
  { value: "modified", label: "ui.003" },
  { value: "size", label: "ui.013" },
  { value: "type", label: "ui.025" },
];

const GROUP_FIELD_OPTIONS: { value: GroupField; label: string }[] = [
  { value: "none", label: "ui.000" },
  { value: "type", label: "ui.025" },
  { value: "modified", label: "ui.003" },
  { value: "size", label: "ui.013" },
];

const PRIORITY_OPTIONS: { value: SortPriority; label: string }[] = [
  { value: "files", label: "ui.019" },
  { value: "folders", label: "ui.020" },
  { value: "none", label: "ui.001" },
];

export function Toolbar(props: Props) {
  const [editing, setEditing] = createSignal(false);
  const [query, setQuery] = createSignal("");
  const [selected, setSelected] = createSignal(0);
  const [submenu, setSubmenu] = createSignal<{ path: string; items: { name: string; path: string }[] } | null>(null);
  const [sortOpen, setSortOpen] = createSignal(false);

  const suggestions = () => buildSuggestions(query(), { recent: props.recent, pins: props.pins, commands: [] });
  const picked = (): Suggestion | undefined => suggestions()[selected()];
  const viewIndex = () => Math.max(0, VIEWS.findIndex((v) => v.mode === props.viewMode));

  function openOmnibox() {
    setQuery(displayPath(props.path, props.homePath));
    setSelected(0);
    setEditing(true);
  }

  function close() {
    setEditing(false);
  }

  function submit(value: string) {
    close();
    const trimmed = value.trim();
    if (trimmed === TRASH_PATH) {
      props.onNavigate(TRASH_PATH);
      return;
    }
    if (trimmed === "~" || trimmed === "~/") {
      props.onNavigate(HOME_PATH);
      return;
    }
    if (trimmed.startsWith("~/") && !props.homePath) {
      props.onNavigate(HOME_PATH);
      return;
    }
    props.onNavigate(normalizePath(expandTilde(trimmed, props.homePath)));
  }

  const crumbs = () =>
    props.path === TRASH_PATH
      ? [{ name: t("ui.173"), path: TRASH_PATH }]
      : breadcrumbSegments(props.path, props.homePath);

  function choose(suggestion: Suggestion) {
    if (suggestion.kind === "pin" || suggestion.kind === "recent") {
      submit(suggestion.value);
      return;
    }
    // 命令与内容搜索分别在 P4/P3 接入，先只关闭弹层。
    close();
  }

  async function openSubmenu(path: string, event: MouseEvent) {
    event.stopPropagation();
    if (submenu()?.path === path) {
      setSubmenu(null);
      return;
    }
    try {
      const res = await listDir(path);
      setSubmenu({
        path,
        items: res.entries.filter((entry) => entry.kind === "directory").map((entry) => ({ name: entry.name, path: entry.path })),
      });
    } catch {
      setSubmenu({ path, items: [] });
    }
  }

  function onKeyDown(event: KeyboardEvent) {
    const list = suggestions();
    if (event.key === "Escape") {
      event.preventDefault();
      close();
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      setSelected((i) => (list.length === 0 ? 0 : (i + 1) % list.length));
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setSelected((i) => (list.length === 0 ? 0 : (i - 1 + list.length) % list.length));
    } else if (event.key === "Enter") {
      event.preventDefault();
      const suggestion = picked();
      if (suggestion) choose(suggestion);
      else if (query().trim()) submit(query());
    }
  }

  return (
    <div class="toolbar">
      <div class="toolbar-row">
        <div class="toolbar-nav">
          <Tooltip label={t("toolbar.back")} shortcut={props.shortcuts["nav.back"]}>
            <button class="toolbar-btn" disabled={!props.canBack} onClick={props.onBack}>
              <Icon descriptor={{ variant: "glyph", name: "back" }} size={16} />
            </button>
          </Tooltip>
          <Tooltip label={t("toolbar.forward")} shortcut={props.shortcuts["nav.forward"]}>
            <button class="toolbar-btn" disabled={!props.canForward} onClick={props.onForward}>
              <Icon descriptor={{ variant: "glyph", name: "forward" }} size={16} />
            </button>
          </Tooltip>
          <Tooltip label={t("toolbar.up")} shortcut={props.shortcuts["nav.up"]}>
            <button class="toolbar-btn" onClick={() => props.onNavigate(parentPath(props.path))}>
              <Icon descriptor={{ variant: "glyph", name: "up" }} size={16} />
            </button>
          </Tooltip>
          <Tooltip label={t("toolbar.refresh")} shortcut={props.shortcuts["nav.refresh"]}>
            <button class="toolbar-btn" onClick={props.onRefresh}>
              <Icon descriptor={{ variant: "glyph", name: "refresh" }} size={16} />
            </button>
          </Tooltip>
        </div>

        <div class="path-bar">
        <Show
          when={editing()}
          fallback={
            <div class="breadcrumbs" title={t("toolbar.editPath")} onClick={openOmnibox}>
              <For each={crumbs()}>
                {(crumb, index) => (
                  <>
                    <Show when={index() > 0}>
                      <span class="crumb-sep">
                        <Icon descriptor={{ variant: "glyph", name: "chevron-right" }} size={10} />
                      </span>
                    </Show>
                    <span class="crumb-wrap">
                      <button
                        class="crumb"
                        classList={{ current: index() === crumbs().length - 1 }}
                        onClick={(e) => {
                          e.stopPropagation();
                          props.onNavigate(crumb.path);
                        }}
                      >
                        {crumb.name}
                      </button>
                      <button
                        class="crumb-menu-trigger"
                        title={t("toolbar.subfolders")}
                        onClick={(e) => void openSubmenu(crumb.path, e)}
                      >
                        <Icon descriptor={{ variant: "glyph", name: "chevron-down" }} size={9} />
                      </button>
                    </span>
                  </>
                )}
              </For>
            </div>
          }
        >
          <input
            class="omnibox-input"
            value={query()}
            autofocus
            onInput={(e) => {
              setQuery(e.currentTarget.value);
              setSelected(0);
            }}
            onKeyDown={onKeyDown}
            onBlur={() => setTimeout(close, 120)}
          />
          <Show when={suggestions().length > 0}>
            <ul class="omnibox-list">
              <For each={suggestions()}>
                {(suggestion, index) => (
                  <li>
                    <button
                      class="omnibox-item"
                      classList={{ selected: index() === selected() }}
                      onMouseDown={(e) => e.preventDefault()}
                      onClick={() => choose(suggestion)}
                    >
                      <span class="omnibox-kind">{t(`omnibox.${suggestion.kind}`)}</span>
                      <span class="omnibox-label">
                        {suggestion.kind === "search" ? t("p2.omnibox.search", suggestion.value) : suggestion.label}
                      </span>
                      <Show when={suggestion.kind === "search" ? t("p2.omnibox.searchHint") : suggestion.detail}>
                        {(detail) => <span class="omnibox-detail">{detail()}</span>}
                      </Show>
                    </button>
                  </li>
                )}
              </For>
            </ul>
          </Show>
        </Show>
        <Show when={submenu()}>
          {(menu) => (
            <>
              <div class="crumb-menu-backdrop" onClick={() => setSubmenu(null)} />
              <ul class="crumb-menu">
                <For each={menu().items} fallback={<li class="crumb-menu-empty">—</li>}>
                  {(item) => (
                    <li>
                      <button
                        class="crumb-menu-item"
                        onClick={() => {
                          setSubmenu(null);
                          props.onNavigate(item.path);
                        }}
                      >
                        {item.name}
                      </button>
                    </li>
                  )}
                </For>
              </ul>
            </>
          )}
        </Show>
        </div>
      </div>

      <div class="toolbar-row toolbar-actions">
        <div class="toolbar-page-actions">
          <Show when={props.trashActive}>
            <Tooltip label={t("ui.362")}>
              <button
                type="button"
                class="btn"
                aria-label={t("ui.362")}
                title={t("ui.362")}
                onClick={props.onEmptyTrash}
              >
                <Icon descriptor={{ variant: "glyph", name: "trash" }} size={14} />
                <span>{t("ui.362")}</span>
              </button>
            </Tooltip>
          </Show>
        </div>
        <div class="toolbar-view-actions">
        <div class="segmented" role="tablist" style={{ width: "164px" }}>
          <span class="segment-thumb" style={{ transform: `translateX(${viewIndex() * 100}%)` }} />
          <For each={VIEWS}>
            {(view) => (
              <button
                class="segment"
                classList={{ active: props.viewMode === view.mode }}
                title={t(view.label)}
                onClick={() => props.onViewMode(view.mode)}
              >
                <Icon descriptor={{ variant: "glyph", name: view.glyph }} size={14} />
              </button>
            )}
          </For>
        </div>
        <div class="sort-menu-wrap">
          <button
            class="toolbar-btn sort-trigger"
            classList={{ active: sortOpen() }}
            title={t("ui.017")}
            aria-label={t("ui.017")}
            onClick={() => setSortOpen((v) => !v)}
          >
            <Icon descriptor={{ variant: "glyph", name: "sort-updown" }} size={16} />
          </button>
          <Show when={sortOpen()}>
            <div class="sort-backdrop" onClick={() => setSortOpen(false)} />
            <div class="sort-popover" role="dialog" aria-label={t("ui.017")}>
              <div class="sort-columns">
                <div class="sort-section">
                  <span class="sort-section-title">{t("ui.018")}</span>
                  <For each={SORT_FIELD_OPTIONS}>
                    {(option) => (
                      <button
                        class="sort-option"
                        classList={{ active: props.sort.sortField === option.value }}
                        onClick={() => props.onSortChange({ sortField: option.value })}
                      >
                        {t(option.label)}
                      </button>
                    )}
                  </For>
                </div>
                <div class="sort-section">
                  <span class="sort-section-title">{t("ui.004")}</span>
                  <For each={GROUP_FIELD_OPTIONS}>
                    {(option) => (
                      <button
                        class="sort-option"
                        classList={{ active: props.sort.groupField === option.value }}
                        onClick={() => props.onSortChange({ groupField: option.value })}
                      >
                        {t(option.label)}
                      </button>
                    )}
                  </For>
                </div>
              </div>
              <div class="sort-section">
                <div class="segmented sort-segment">
                  <button
                    class="segment"
                    classList={{ active: props.sort.sortAscending }}
                    onClick={() => props.onSortChange({ sortAscending: true })}
                  >
                    {t("sort.ascending")}
                  </button>
                  <button
                    class="segment"
                    classList={{ active: !props.sort.sortAscending }}
                    onClick={() => props.onSortChange({ sortAscending: false })}
                  >
                    {t("sort.descending")}
                  </button>
                </div>
              </div>
              <div class="sort-section">
                <span class="sort-section-title">{t("ui.016")}</span>
                <div class="segmented sort-segment">
                  <For each={PRIORITY_OPTIONS}>
                    {(option) => (
                      <button
                        class="segment"
                        classList={{ active: props.sort.sortPriority === option.value }}
                        onClick={() => props.onSortChange({ sortPriority: option.value })}
                      >
                        {t(option.label)}
                      </button>
                    )}
                  </For>
                </div>
              </div>
              <button class="sort-reset" onClick={props.onResetDirectoryPrefs}>
                {t("directory.reset")}
              </button>
            </div>
          </Show>
        </div>
        <Tooltip label={t("ui.599")}>
          <button
            class="toolbar-btn"
            classList={{ active: props.previewOpen }}
            aria-label={t("ui.599")}
            onClick={props.onTogglePreview}
          >
            <Icon descriptor={{ variant: "glyph", name: "preview" }} size={16} />
          </button>
        </Tooltip>
        <Tooltip label={t("toolbar.infoPanel")}>
          <button
            class="toolbar-btn"
            classList={{ active: props.infoOpen }}
            aria-label={t("toolbar.infoPanel")}
            onClick={props.onToggleInfo}
          >
            <Icon descriptor={{ variant: "glyph", name: "info" }} size={16} />
          </button>
        </Tooltip>
        </div>
      </div>
    </div>
  );
}
