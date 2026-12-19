import { createEffect, createSignal, For } from "solid-js";
import { Icon } from "../../components/icon/Icon";
import { EntryIcon } from "../../components/icon/EntryIcon";
import { listDir, type FileEntry } from "../../lib/ipc";
import {
  filterEntries,
  sortEntries,
  type HideSettings,
  type SortSettings,
} from "../file-list/sort";
import { startEntryDrag } from "../drag-drop/drop-actions";

type Props = {
  path: string;
  entries: FileEntry[];
  sort: SortSettings;
  hide: HideSettings;
  selectedPaths: string[];
  onSelect: (entry: FileEntry, event?: MouseEvent) => void;
  onOpen: (entry: FileEntry) => void;
  onContextMenu?: (entry: FileEntry, event: MouseEvent) => void;
};

type Column = { path: string; entries: FileEntry[] };

/** 分栏（Miller Columns）：每选一个目录就在右侧追加一列，选文件则收起右侧列。 */
export function ColumnsView(props: Props) {
  const [columns, setColumns] = createSignal<Column[]>([{ path: props.path, entries: props.entries }]);
  let lastPath = props.path;

  // 目录变化时重置整组列；同一目录内排序/过滤变化时只更新根列，保留已展开的子列。
  createEffect(() => {
    const path = props.path;
    const entries = props.entries;
    if (path !== lastPath) {
      lastPath = path;
      setColumns([{ path, entries }]);
      return;
    }
    setColumns((cols) =>
      cols.length === 0 ? [{ path, entries }] : [{ ...cols[0]!, path, entries }, ...cols.slice(1)],
    );
  });

  const entriesOf = (column: Column) => sortEntries(filterEntries(column.entries, props.hide), props.sort);

  const pick = async (index: number, entry: FileEntry) => {
    props.onSelect(entry);
    if (entry.kind !== "directory") {
      setColumns((cols) => cols.slice(0, index + 1));
      return;
    }
    if (columns()[index + 1]?.path === entry.path) {
      setColumns((cols) => cols.slice(0, index + 2));
      return;
    }
    try {
      const res = await listDir(entry.path);
      setColumns((cols) => [...cols.slice(0, index + 1), { path: entry.path, entries: res.entries }]);
    } catch {
      setColumns((cols) => cols.slice(0, index + 1));
    }
  };

  return (
    <div class="columns-view">
      <For each={columns()}>
        {(column, index) => (
          <div class="columns-col" data-path={column.path} data-drop-dir={column.path}>
            <For each={entriesOf(column)}>
              {(entry) => (
                <button
                  class="columns-item"
                  classList={{
                    selected:
                      props.selectedPaths.includes(entry.path) || columns()[index() + 1]?.path === entry.path,
                  }}
                  data-drop-dir={entry.kind === "directory" ? entry.path : undefined}
                  draggable={true}
                  onDragStart={(e) => startEntryDrag(e, entry, props.selectedPaths)}
                  onClick={(e) => void pick(index(), entry)}
                  onDblClick={() => props.onOpen(entry)}
                  onContextMenu={(e) => props.onContextMenu?.(entry, e)}
                >
                  <EntryIcon entry={entry} size={16} />
                  <span class="file-name">{entry.name}</span>
                </button>
              )}
            </For>
          </div>
        )}
      </For>
    </div>
  );
}
