import { createMemo, createSignal, For, onCleanup, onMount } from "solid-js";
import { Icon } from "../../components/icon/Icon";
import { EntryIcon } from "../../components/icon/EntryIcon";
import { t } from "../../i18n";
import type { FileEntry } from "../../lib/ipc";
import {
  collapsedGroupsFor,
  groupLabelKey,
  groupScope,
  subscribeGroupCollapsed,
  toggleGroupCollapsedInScope,
  type EntryGroup,
} from "./sort";
import { computeVariableWindow } from "./virtual";
import { startEntryDrag } from "../drag-drop/drop-actions";

const CELL_WIDTH = 120;
const CELL_HEIGHT = 120;
const ICON_SIZE = 44;
const GROUP_HEADER_HEIGHT = 30;

type Props = {
  groups: EntryGroup[];
  viewScale?: number;
  selectedPaths: string[];
  onSelect: (entry: FileEntry, event?: MouseEvent) => void;
  onOpen: (entry: FileEntry) => void;
  onContextMenu?: (entry: FileEntry, event: MouseEvent) => void;
  onEmptyDoubleClick?: () => void;
};

type GridRow =
  | { type: "header"; key: string; height: number }
  | { type: "cells"; key: string; entries: FileEntry[]; height: number };

function Cell(props: {
  entry: FileEntry;
  selected: boolean;
  selectedPaths: string[];
  iconSize: number;
  onSelect: Props["onSelect"];
  onOpen: Props["onOpen"];
  onContextMenu: Props["onContextMenu"];
}) {
  return (
    <button
      class="icon-cell"
      classList={{ selected: props.selected }}
      data-drop-dir={props.entry.kind === "directory" ? props.entry.path : undefined}
      draggable={true}
      onDragStart={(e) => startEntryDrag(e, props.entry, props.selectedPaths)}
      onClick={(e) => props.onSelect(props.entry, e)}
      onDblClick={() => props.onOpen(props.entry)}
      onContextMenu={(e) => props.onContextMenu?.(props.entry, e)}
      title={props.entry.name}
    >
      <EntryIcon entry={props.entry} size={props.iconSize} />
      <span class="icon-cell-name">{props.entry.name}</span>
    </button>
  );
}

export function IconGrid(props: Props) {
  const [scrollTop, setScrollTop] = createSignal(0);
  const [viewport, setViewport] = createSignal(600);
  const [width, setWidth] = createSignal(960);
  const [collapsedVersion, setCollapsedVersion] = createSignal(0);
  onMount(() => onCleanup(subscribeGroupCollapsed(() => setCollapsedVersion((version) => version + 1))));

  const scope = () => groupScope(props.groups);
  const isCollapsed = (key: string) => {
    collapsedVersion();
    return Boolean(collapsedGroupsFor(scope())[key]);
  };
  const toggleGroup = (key: string) => toggleGroupCollapsedInScope(scope(), key);

  const scale = () => props.viewScale ?? 1;
  const cellWidth = () => Math.round(CELL_WIDTH * scale());
  const cellHeight = () => Math.round(CELL_HEIGHT * scale());
  const iconSize = () => Math.max(1, Math.round(ICON_SIZE * scale()));
  const columns = () => Math.max(1, Math.floor(width() / cellWidth()));
  const flat = () => props.groups.length === 1 && props.groups[0]?.key === "";

  // 分组网格按「组标题行 / 条目行」展开成等高或不等高的行列表，再用变高窗口只渲染可见行。
  const rows = createMemo(() => {
    const cols = columns();
    const headerHeight = Math.round(GROUP_HEADER_HEIGHT * scale());
    const rowHeight = cellHeight();
    const out: GridRow[] = [];
    for (const group of props.groups) {
      if (group.key) out.push({ type: "header", key: group.key, height: headerHeight });
      if (group.key && isCollapsed(group.key)) continue;
      for (let index = 0; index < group.entries.length; index += cols) {
        out.push({
          type: "cells",
          key: `${group.key}:${index}`,
          entries: group.entries.slice(index, index + cols),
          height: rowHeight,
        });
      }
    }
    return out;
  });
  const range = () => computeVariableWindow(scrollTop(), viewport(), rows().map((row) => row.height), 2);
  const visibleRows = () => rows().slice(range().start, range().end);

  return (
    <div
      class="icon-grid"
      ref={(el) => {
        const update = () => {
          setViewport(el.clientHeight);
          setWidth(el.clientWidth);
        };
        update();
        new ResizeObserver(update).observe(el);
      }}
      onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
      onDblClick={(e) => {
        if (!(e.target as HTMLElement).closest(".icon-cell, .file-group-header")) props.onEmptyDoubleClick?.();
      }}
    >
      <div class={flat() ? "icon-grid-flat" : "icon-grid-groups"}>
        <div style={{ height: `${range().topPad}px` }} />
        <For each={visibleRows()}>
          {(row) =>
            row.type === "header" ? (
              <button
                class="file-group-header"
                classList={{ collapsed: isCollapsed(row.key) }}
                style={{ height: `${row.height}px`, "box-sizing": "border-box" }}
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
                class="icon-grid-row"
                style={{
                  "grid-template-columns": `repeat(${columns()}, ${cellWidth()}px)`,
                  height: `${row.height}px`,
                  "box-sizing": "border-box",
                }}
              >
                <For each={row.entries}>
                  {(entry) => (
                    <Cell
                      entry={entry}
                      iconSize={iconSize()}
                      selected={props.selectedPaths.includes(entry.path)}
                      selectedPaths={props.selectedPaths}
                      onSelect={props.onSelect}
                      onOpen={props.onOpen}
                      onContextMenu={props.onContextMenu}
                    />
                  )}
                </For>
              </div>
            )
          }
        </For>
        <div style={{ height: `${range().bottomPad}px` }} />
      </div>
    </div>
  );
}
