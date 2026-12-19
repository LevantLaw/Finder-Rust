import { createEffect, createSignal, onCleanup, Show } from "solid-js";
import { convertFileSrc } from "@tauri-apps/api/core";
import { Icon } from "./Icon";
import { NativeFolderIcon } from "./NativeFolderIcon";
import { shouldUseNativeFolderIcon } from "./folder-icon-policy";
import { thumbnail, type FileEntry } from "../../lib/ipc";
import { LruCache } from "../../lib/lru-cache";
import { resolveThumbnailPixelSize, shouldShowThumbnail, thumbnailCategory } from "../../features/thumbnails/thumbnail-policy";
import { thumbnailSettings } from "../../features/thumbnails/thumbnail-settings";

type Props = {
  entry: FileEntry;
  size: number;
  maxPixelSize?: number;
  lazy?: boolean;
  /** 缩略图生成失败时是否回退原图（画廊图片使用）。 */
  fallbackOriginal?: boolean;
  /** 画廊大预览不受列表缩略图开关影响。 */
  respectSettings?: boolean;
};

const MAX_CACHE_ENTRIES = 512;
const MAX_CACHE_CHARS = 256 * 1024;
const cache = new LruCache<string, string>(MAX_CACHE_ENTRIES, MAX_CACHE_CHARS);
const pending = new Map<string, Promise<string | null>>();

function cacheKey(entry: FileEntry, maxPixelSize: number): string {
  return `${entry.path}\u0000${entry.modifiedMs ?? ""}\u0000${entry.size}\u0000${maxPixelSize}`;
}

function requestThumbnail(entry: FileEntry, maxPixelSize: number): Promise<string | null> {
  const key = cacheKey(entry, maxPixelSize);
  const cached = cache.get(key);
  if (cached) return Promise.resolve(cached);
  const inFlight = pending.get(key);
  if (inFlight) return inFlight;
  const request = thumbnail(entry.path, maxPixelSize)
    .then((path) => {
      if (path) cache.set(key, path, key.length + path.length);
      return path;
    })
    .catch(() => null)
    .finally(() => {
      pending.delete(key);
    });
  pending.set(key, request);
  return request;
}

/** 文件视图统一图标入口：按缩略图开关请求缓存缩略图，失败或关闭时回退类型图标。 */
export function EntryIcon(props: Props) {
  const [src, setSrc] = createSignal<string>();
  const [failed, setFailed] = createSignal(false);
  const [visible, setVisible] = createSignal(!props.lazy);
  const [observerEl, setObserverEl] = createSignal<HTMLElement>();
  let observer: IntersectionObserver | undefined;
  onCleanup(() => observer?.disconnect());

  createEffect(() => {
    if (!props.lazy || visible()) {
      observer?.disconnect();
      observer = undefined;
      setObserverEl(undefined);
      return;
    }
    const node = observerEl();
    if (!node) return;
    if (typeof IntersectionObserver === "undefined") {
      setVisible(true);
      return;
    }
    observer?.disconnect();
    observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((item) => item.isIntersecting)) {
          observer?.disconnect();
          observer = undefined;
          setVisible(true);
        }
      },
      { rootMargin: "200px" },
    );
    observer.observe(node);
    onCleanup(() => observer?.disconnect());
  });

  createEffect(() => {
    const entry = props.entry;
    const pixelSize = resolveThumbnailPixelSize(props.size, {
      devicePixelRatio: typeof window !== "undefined" ? window.devicePixelRatio : 1,
      minPixelSize: props.maxPixelSize,
    });
    const respectSettings = props.respectSettings !== false;
    const fallbackOriginal = props.fallbackOriginal === true;
    const enabled =
      thumbnailCategory(entry) !== null &&
      (respectSettings ? shouldShowThumbnail(entry, thumbnailSettings()) : true);
    setSrc(undefined);
    setFailed(false);
    if (!visible() || !enabled) return;
    let active = true;
    onCleanup(() => {
      active = false;
    });
    void requestThumbnail(entry, pixelSize).then((cached) => {
      if (!active) return;
      if (cached) setSrc(convertFileSrc(cached));
      else if (fallbackOriginal) setSrc(convertFileSrc(entry.path));
    });
  });

  const lazyPlaceholder = () => (
    <span
      ref={(el) => setObserverEl(el)}
      class="icon"
      style={{ width: `${props.size}px`, height: `${props.size}px`, display: "inline-block" }}
      aria-hidden="true"
      data-icon-loading="lazy"
    />
  );

  return (
    <Show
      when={shouldUseNativeFolderIcon(props.entry)}
      fallback={
        <Show when={visible()} fallback={lazyPlaceholder()}>
          <Show when={src() && !failed()} fallback={<Icon descriptor={props.entry.icon} size={props.size} />}>
            <img
              class="icon"
              width={props.size}
              height={props.size}
              src={src()!}
              alt=""
              loading={props.lazy ? "lazy" : undefined}
              onError={() => setFailed(true)}
            />
          </Show>
        </Show>
      }
    >
      <Show when={visible()} fallback={lazyPlaceholder()}>
        <NativeFolderIcon
          path={props.entry.path}
          size={props.size}
          modifiedMs={props.entry.modifiedMs}
        />
      </Show>
    </Show>
  );
}
