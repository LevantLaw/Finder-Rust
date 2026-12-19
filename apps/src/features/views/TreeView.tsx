import { createMemo, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { Icon } from "../../components/icon/Icon";
import { EntryIcon } from "../../components/icon/EntryIcon";
import { t } from "../../i18n";
import { listDir, type FileEntry } from "../../lib/ipc";
import { startEntryDrag } from "../drag-drop/drop-actions";
import {
  collapsedGroupsFor,
  filterEntries,
  groupLabelKey,
  groupScope,
  sortEntries,
  subscribeGroupCollapsed,
  toggleGroupCollapsedInScope,
  type EntryGroup,
  type HideSettings,
  type SortSettings,
} from "../file-list/sort";

type Props = {
  groups: EntryGroup[];
  viewScale?: number;
  sort: SortSettings;
  hide: HideSettings;
  selectedPaths: string[];
  onSelect: (entry: FileEntry, event?: MouseEvent) => void;
  onOpen: (entry: FileEntry) => void;
  onContextMenu?: (entry: FileEntry, event: MouseEvent) => void;
};

/** 树形视图：按需展开子目录，点击选择，双击打开。 */
export function TreeView(props: Props) {
  const [collapsedVersion, setCollapsedVersion] = createSignal(0);
  onMount(() => onCleanup(subscribeGroupCollapsed(() => setCollapsedVersion((version) => version + 1))));

  const scope = () => groupScope(props.groups);
  const isCollapsed = (key: string) => {
    collapsedVersion();
    return Boolean(collapsedGroupsFor(scope())[key]);
  };
  const toggleGroup = (key: string) => toggleGroupCollapsedInScope(scope(), key);

  return (
    <div class="tree-view">
      <For each={props.groups}>
        {(group) => (
          <>
            <Show when={group.key}>
              <button
                class="file-group-header"
                classList={{ collapsed: isCollapsed(group.key) }}
                aria-expanded={!isCollapsed(group.key)}
                title={isCollapsed(group.key) ? t("p2.sidebar.expand") : t("p2.sidebar.collapse")}
                onClick={(e) => {
                  if (e.detail <= 1) toggleGroup(group.key);
                }}
              >
                <span class="group-chevron" classList={{ expanded: !isCollapsed(group.key) }}>
                  <Icon descriptor={{ variant: "glyph", name: "chevron-right" }} size={Math.max(1, Math.round(10 * (props.viewScale ?? 1)))} />
                </span>
                <span>{t(groupLabelKey(group.key))}</span>
              </button>
            </Show>
            <Show when={!group.key || !isCollapsed(group.key)}>
              <For each={group.entries}>
                {(entry) => (
                  <TreeNode
                    entry={entry}
                    depth={0}
                    viewScale={props.viewScale}
                    sort={props.sort}
                    hide={props.hide}
                    selectedPaths={props.selectedPaths}
                    onSelect={props.onSelect}
                    onOpen={props.onOpen}
                    onContextMenu={props.onContextMenu}
                  />
                )}
              </For>
            </Show>
          </>
        )}
      </For>
    </div>
  );
}

function TreeNode(props: {
  entry: FileEntry;
  depth: number;
  viewScale?: number;
  sort: SortSettings;
  hide: HideSettings;
  selectedPaths: string[];
  onSelect: (entry: FileEntry, event?: MouseEvent) => void;
  onOpen: (entry: FileEntry) => void;
  onContextMenu?: (entry: FileEntry, event: MouseEvent) => void;
}) {
  const [expanded, setExpanded] = createSignal(false);
  const [children, setChildren] = createSignal<FileEntry[]>();
  const visibleChildren = createMemo(() => {
    const raw = children();
    return raw ? sortEntries(filterEntries(raw, props.hide), props.sort) : undefined;
  });
  const scale = () => props.viewScale ?? 1;
  const iconSize = () => Math.max(1, Math.round(16 * scale()));

  const toggle = async (e: MouseEvent) => {
    e.stopPropagation();
    if (props.entry.kind !== "directory") return;
    if (!expanded() && !children()) {
      try {
        const res = await listDir(props.entry.path);
        setChildren(res.entries);
      } catch {
        setChildren([]);
      }
    }
    setExpanded((v) => !v);
  };

  return (
    <>
      <div
        class="tree-row"
        classList={{ selected: props.selectedPaths.includes(props.entry.path) }}
        style={{ "padding-left": `${Math.round((props.depth * 16 + 8) * scale())}px` }}
        data-drop-dir={props.entry.kind === "directory" ? props.entry.path : undefined}
        draggable={true}
        onDragStart={(e) => startEntryDrag(e, props.entry, props.selectedPaths)}
        onClick={(e) => props.onSelect(props.entry, e)}
        onDblClick={() => props.onOpen(props.entry)}
        onContextMenu={(e) => props.onContextMenu?.(props.entry, e)}
      >
        <button
          class="tree-toggle"
          classList={{ expanded: expanded() }}
          aria-expanded={props.entry.kind === "directory" ? expanded() : undefined}
          onClick={(e) => void toggle(e)}
        >
          <Show when={props.entry.kind === "directory"}>
            <Icon
              descriptor={{ variant: "glyph", name: "chevron-right" }}
              size={Math.max(1, Math.round(10 * scale()))}
            />
          </Show>
        </button>
        <EntryIcon entry={props.entry} size={iconSize()} />
        <span class="file-name">{props.entry.name}</span>
      </div>
      <Show when={expanded() && visibleChildren()}>
        {(list) => (
          <For each={list()}>
            {(child) => (
              <TreeNode
                entry={child}
                depth={props.depth + 1}
                viewScale={props.viewScale}
                sort={props.sort}
                hide={props.hide}
                selectedPaths={props.selectedPaths}
                onSelect={props.onSelect}
                onOpen={props.onOpen}
                onContextMenu={props.onContextMenu}
              />
            )}
          </For>
        )}
      </Show>
    </>
  );
}
