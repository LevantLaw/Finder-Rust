import { createEffect, createMemo, createSignal, Show } from "solid-js";
import { Icon } from "./Icon";
import {
  ensureFolderCover,
  ensureNativeFolderIcon,
  folderCoverSettled,
  folderCoverUrl,
  folderPhotoCovers,
  nativeFolderIconStatus,
  nativeFolderIconUrl,
} from "./folder-icon-cache";
import { folderCoverCacheKey, resolveFolderIconSource } from "./folder-icon-policy";
import { resolveThumbnailPixelSize } from "../../features/thumbnails/thumbnail-policy";

/**
 * 目录条目统一图标：系统原生文件夹图标（NSWorkspace.iconForFile）。
 * 加载中显示等尺寸透明占位，失败才回退中性描边文件夹；开启照片封面且命中时优先显示封面。
 */
export function NativeFolderIcon(props: { path: string; size: number; modifiedMs?: number | null }) {
  const [coverFailed, setCoverFailed] = createSignal(false);
  const coverPixelSize = createMemo(() =>
    resolveThumbnailPixelSize(props.size, {
      devicePixelRatio: typeof window !== "undefined" ? window.devicePixelRatio : 1,
    }),
  );
  const coverKey = createMemo(() =>
    folderCoverCacheKey(props.path, props.modifiedMs ?? null, coverPixelSize()),
  );

  createEffect(() => {
    props.path;
    props.modifiedMs;
    props.size;
    setCoverFailed(false);
  });

  createEffect(() => {
    const path = props.path;
    if (!path) return;
    if (!folderPhotoCovers() || coverFailed()) {
      ensureNativeFolderIcon(path);
      return;
    }
    const key = coverKey();
    ensureFolderCover(key, path, props.modifiedMs ?? null, coverPixelSize());
    if (folderCoverSettled(key) && !folderCoverUrl(key)) ensureNativeFolderIcon(path);
  });

  const source = createMemo(() =>
    resolveFolderIconSource({
      coversEnabled: folderPhotoCovers() && !coverFailed(),
      coverUrl: folderCoverUrl(coverKey()),
      nativeUrl: nativeFolderIconUrl(props.path),
    }),
  );

  return (
    <Show
      when={source() === "cover"}
      fallback={
        <Show
          when={source() === "native" ? nativeFolderIconUrl(props.path) : undefined}
          fallback={
            <Show
              when={nativeFolderIconStatus(props.path) === "pending"}
              fallback={<Icon descriptor={{ variant: "glyph", name: "folder" }} size={props.size} />}
            >
              <span
                class="icon"
                style={{ width: `${props.size}px`, height: `${props.size}px`, display: "inline-block" }}
                aria-hidden="true"
                data-folder-icon="loading"
              />
            </Show>
          }
        >
          {(src) => (
            <img
              class="icon"
              width={props.size}
              height={props.size}
              src={src()}
              alt=""
              data-folder-icon="native"
              style={{ width: `${props.size}px`, height: `${props.size}px` }}
            />
          )}
        </Show>
      }
    >
      <img
        class="icon"
        width={props.size}
        height={props.size}
        src={folderCoverUrl(coverKey())}
        alt=""
        data-folder-icon="cover"
        style={{
          width: `${props.size}px`,
          height: `${props.size}px`,
          "object-fit": "cover",
          "border-radius": `${Math.max(2, Math.round(props.size * 0.2))}px`,
          "box-shadow": "0 0 0 1px rgba(0, 0, 0, 0.12)",
          "background-color": "rgba(127, 127, 127, 0.12)",
        }}
        onError={() => setCoverFailed(true)}
      />
    </Show>
  );
}
