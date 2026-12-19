import { createMemo, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { Icon } from "../../components/icon/Icon";
import { EntryIcon } from "../../components/icon/EntryIcon";
import { NativeFolderIcon } from "../../components/icon/NativeFolderIcon";
import { t } from "../../i18n";
import type { FileEntry } from "../../lib/ipc";
import { kindLabel, formatTimestamp } from "../info-panel/format";
import { formatSize } from "./format";
import {
  collapsedGroupsFor,
  groupLabelKey,
  groupScope,
  subscribeGroupCollapsed,
  toggleGroupCollapsedInScope,
  type EntryGroup,
  type SortField,
} from "./sort";
import { computeWindow } from "./virtual";
import { startEntryDrag } from "../drag-drop/drop-actions";

const ROW_HEIGHT = 30;

const COLUMNS: { key: SortField; label: string; numeric: boolean }[] = [
  { key: "name", label: "fileList.name", numeric: false },
  { key: "modified", label: "fileList.modified", numeric: false },
  { key: "size", label: "fileList.size", numeric: true },
  { key: "type", label: "ui.025", numeric: false },
];

type Row = { type: "header"; key: string } | { type: "entry"; entry: FileEntry };

export function FileList(props: {
  groups: EntryGroup[];
  viewScale?: number;
  selectedPaths: string[];
  sortField: SortField;
  sortAscending: boolean;
  onSort: (field: SortField) => void;
  onSelect: (entry: FileEntry, event?: MouseEvent) => void;
  onOpen: (entry: FileEntry) => void;
  onContextMenu?: (entry: FileEntry, event: MouseEvent) => void;
  onEmptyDoubleClick?: () => void;
  /** 当前目录路径，用于空状态展示原生文件夹图标。 */
  folderPath?: string;
}) {
  const [scrollTop, setScrollTop] = createSignal(0);
  const [viewport, setViewport] = createSignal(600);
  const [collapsedVersion, setCollapsedVersion] = createSignal(0);
  onMount(() => onCleanup(subscribeGroupCollapsed(() => setCollapsedVersion((version) => version + 1))));

  const scope = () => groupScope(props.groups);
  const isCollapsed = (key: string) => {
    collapsedVersion();
    return Boolean(collapsedGroupsFor(scope())[key]);
  };
  const toggleGroup = (key: string) => toggleGroupCollapsedInScope(scope(), key);

  const rows = createMemo(() => {
    const out: Row[] = [];
    for (const group of props.groups) {
      if (group.key) out.push({ type: "header", key: group.key });
      if (group.key && isCollapsed(group.key)) continue;
      for (const entry of group.entries) out.push({ type: "entry", entry });
    }
    return out;
  });
  const scale = () => props.viewScale ?? 1;
  const rowHeight = () => Math.round(ROW_HEIGHT * scale());
  const iconSize = () => Math.max(1, Math.round(16 * scale()));
  const range = () => computeWindow(scrollTop(), viewport(), rowHeight(), rows().length);
  const visible = () => rows().slice(range().start, range().end);

  return (
    <div class="file-list-wrap">
      <div class="file-list-header">
        <For each={COLUMNS}>
          {(column) => (
            <button
              class="file-list-header-cell"
              classList={{ name: column.key === "name", numeric: column.numeric, sorted: props.sortField === column.key }}
              onClick={() => props.onSort(column.key)}
            >
              <span>{t(column.label)}</span>
              {props.sortField === column.key ? <span class="sort-arrow">{props.sortAscending ? "▲" : "▼"}</span> : null}
            </button>
          )}
        </For>
      </div>
      <div
        class="file-list"
        ref={(el) => {
          const update = () => setViewport(el.clientHeight);
          update();
          new ResizeObserver(update).observe(el);
        }}
        onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
        onDblClick={(e) => {
          if (!(e.target as HTMLElement).closest(".file-row, .file-group-header")) props.onEmptyDoubleClick?.();
        }}
      >
        <Show when={rows().length === 0}>
          <div class="empty-state">
            <Show
              when={props.folderPath}
              fallback={<Icon descriptor={{ variant: "glyph", name: "folder" }} size={48} />}
            >
              {(path) => <NativeFolderIcon path={path()} size={48} />}
            </Show>
            <p class="empty-state-title">{t("ui.084")}</p>
          </div>
        </Show>
        <div style={{ height: `${range().topPad}px` }} />
        <For each={visible()}>
          {(row) =>
            row.type === "header" ? (
              <button
                class="file-group-header"
                classList={{ collapsed: isCollapsed(row.key) }}
                style={{ height: `${rowHeight()}px` }}
                aria-expanded={!isCollapsed(row.key)}
                title={isCollapsed(row.key) ? t("p2.sidebar.expand") : t("p2.sidebar.collapse")}
                onClick={(e) => {
                  if (e.detail <= 1) toggleGroup(row.key);
                }}
              >
                <span class="group-chevron" classList={{ expanded: !isCollapsed(row.key) }}>
                  <Icon descriptor={{ variant: "glyph", name: "chevron-right" }} size={Math.max(1, Math.round(10 * scale()))} />
                </span>
                <span>{t(groupLabelKey(row.key))}</span>
              </button>
            ) : (
              <div
                class="file-row"
                classList={{ selected: props.selectedPaths.includes(row.entry.path) }}
                style={{ height: `${rowHeight()}px` }}
                data-drop-dir={row.entry.kind === "directory" ? row.entry.path : undefined}
                draggable={true}
                onDragStart={(e) => startEntryDrag(e, row.entry, props.selectedPaths)}
                onClick={(e) => props.onSelect(row.entry, e)}
                onDblClick={() => props.onOpen(row.entry)}
                onContextMenu={(e) => props.onContextMenu?.(row.entry, e)}
              >
                <EntryIcon entry={row.entry} size={iconSize()} />
                <span class="file-name">{row.entry.name}</span>
                <span class="file-date">{formatTimestamp(row.entry.modifiedMs)}</span>
                <span class="file-size">{row.entry.kind === "directory" ? "" : formatSize(row.entry.size)}</span>
                <span class="file-kind">{kindLabel(row.entry)}</span>
              </div>
            )
          }
        </For>
        <div style={{ height: `${range().bottomPad}px` }} />
      </div>
    </div>
  );
}
