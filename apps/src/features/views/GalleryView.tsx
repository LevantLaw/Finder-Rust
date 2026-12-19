import { createEffect, createSignal, For, onCleanup, Show } from "solid-js";
import { Icon } from "../../components/icon/Icon";
import { EntryIcon } from "../../components/icon/EntryIcon";
import { NativeFolderIcon } from "../../components/icon/NativeFolderIcon";
import type { FileEntry } from "../../lib/ipc";
import { formatSize } from "../file-list/format";
import type { EntryGroup } from "../file-list/sort";
import { kindLabel } from "../info-panel/format";
import { t } from "../../i18n";

type Props = {
  groups: EntryGroup[];
  selectedPaths: string[];
  onSelect: (entry: FileEntry, event?: MouseEvent) => void;
  onOpen: (entry: FileEntry) => void;
  onContextMenu?: (entry: FileEntry, event: MouseEvent) => void;
  /** 当前目录路径，用于空状态展示原生文件夹图标。 */
  folderPath?: string;
};

function isImage(entry: FileEntry): boolean {
  return entry.icon.variant === "fileType" && entry.icon.key === "image";
}

/** 画廊视图：上方大预览舞台，下方横向缩略图条；大小固定，不随视图缩放档位变化。 */
export function GalleryView(props: Props) {
  const [stripEl, setStripEl] = createSignal<HTMLDivElement>();
  const entries = () => props.groups.flatMap((group) => group.entries);
  const currentIndex = () => {
    const list = entries();
    const index = list.findIndex((entry) => props.selectedPaths.includes(entry.path));
    return index >= 0 ? index : list.length > 0 ? 0 : -1;
  };
  const current = () => entries()[currentIndex()];

  // 进入画廊或当前选中项被过滤掉时，默认选中第一项。
  createEffect(() => {
    const list = entries();
    if (list.length > 0 && !list.some((entry) => props.selectedPaths.includes(entry.path))) {
      props.onSelect(list[0]!);
    }
  });

  // 键盘切换选中项时把对应缩略图滚进可视区域。
  createEffect(() => {
    const entry = current();
    const strip = stripEl();
    if (!entry || !strip) return;
    const item = Array.from(strip.children).find(
      (child) => (child as HTMLElement).dataset.path === entry.path,
    ) as HTMLElement | undefined;
    item?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  const selectAt = (index: number) => {
    const entry = entries()[index];
    if (entry) props.onSelect(entry);
  };

  return (
    <div class="gallery-view">
      <Show
        when={entries().length > 0}
        fallback={
          <div class="empty-state">
            <Show
              when={props.folderPath}
              fallback={<Icon descriptor={{ variant: "glyph", name: "folder" }} size={48} />}
            >
              {(path) => <NativeFolderIcon path={path()} size={48} />}
            </Show>
            <p class="empty-state-title">{t("ui.084")}</p>
          </div>
        }
      >
        <div
          class="gallery-stage"
          onDblClick={() => {
            const entry = current();
            if (entry) props.onOpen(entry);
          }}
        >
          <button
            class="gallery-nav prev"
            disabled={currentIndex() <= 0}
            title={t("preview.previous-file")}
            aria-label={t("preview.previous-file")}
            onClick={(e) => {
              e.stopPropagation();
              selectAt(currentIndex() - 1);
            }}
            onDblClick={(e) => e.stopPropagation()}
          >
            <Icon descriptor={{ variant: "glyph", name: "chevron-right" }} size={18} />
          </button>
          <div class="gallery-stage-media">
            <Show when={current()}>
              {(entry) => (
                <EntryIcon
                  entry={entry()}
                  size={96}
                  maxPixelSize={2048}
                  respectSettings={false}
                  fallbackOriginal={isImage(entry())}
                />
              )}
            </Show>
          </div>
          <Show when={current()}>
            {(entry) => (
              <div class="gallery-stage-caption">
                <div class="gallery-stage-name">{entry().name}</div>
                <div class="gallery-stage-meta">
                  {entry().kind === "directory"
                    ? t("p2.kind.folder")
                    : `${kindLabel(entry())} · ${formatSize(entry().size)}`}
                </div>
              </div>
            )}
          </Show>
          <button
            class="gallery-nav next"
            disabled={currentIndex() >= entries().length - 1}
            title={t("preview.next-file")}
            aria-label={t("preview.next-file")}
            onClick={(e) => {
              e.stopPropagation();
              selectAt(currentIndex() + 1);
            }}
            onDblClick={(e) => e.stopPropagation()}
          >
            <Icon descriptor={{ variant: "glyph", name: "chevron-right" }} size={18} />
          </button>
        </div>
        <div class="gallery-strip" ref={setStripEl}>
          <For each={entries()}>
            {(entry) => (
              <button
                class="gallery-strip-item"
                classList={{ selected: props.selectedPaths.includes(entry.path) }}
                data-path={entry.path}
                title={entry.name}
                onClick={(e) => props.onSelect(entry, e)}
                onDblClick={() => props.onOpen(entry)}
                onContextMenu={(e) => props.onContextMenu?.(entry, e)}
              >
                <div class="gallery-strip-thumb">
                  <EntryIcon entry={entry} size={56} maxPixelSize={256} lazy />
                </div>
                <span class="gallery-strip-name">{entry.name}</span>
              </button>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}
