// 原生文件夹图标与“文件夹照片封面”的缓存、去重与响应式设置读取。
import { createSignal } from "solid-js";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  appIconSrc,
  getSetting,
  iconsForPaths,
  photoFolderCover,
  SETTING_CHANGED_EVENT,
  setSetting,
  thumbnail,
  type PhotoCover,
} from "../../lib/ipc";
import { LruCache } from "../../lib/lru-cache";
import { parseBool } from "../../features/file-list/sort";
import {
  folderCoverCacheKey,
  folderCoverLookupKey,
  folderThumbCacheKey,
  shouldUseNativeFolderIcon,
} from "./folder-icon-policy";

// ---------- 设置：folder_photo_covers（默认关闭，设置页写入后实时生效） ----------

const COVER_SETTING_KEY = "folder_photo_covers";
const [folderPhotoCovers, setFolderPhotoCovers] = createSignal(false);

export { folderPhotoCovers };

export function applyFolderPhotoCovers(raw: string | null | undefined): void {
  setFolderPhotoCovers(parseBool(raw, false));
}

export async function loadFolderPhotoCovers(): Promise<void> {
  try {
    applyFolderPhotoCovers(await getSetting(COVER_SETTING_KEY));
  } catch {
    // 读取失败保持默认关闭。
  }
}

/** 设置页也可直接调用；写入成功后会经 SETTING_CHANGED_EVENT 同步到全局 signal。 */
export function persistFolderPhotoCovers(checked: boolean): Promise<void> {
  setFolderPhotoCovers(checked);
  return setSetting(COVER_SETTING_KEY, checked ? "true" : "false");
}

if (typeof window !== "undefined") {
  window.addEventListener(SETTING_CHANGED_EVENT, (event) => {
    const detail = (event as CustomEvent<{ key?: string; value?: string }>).detail;
    if (detail?.key === COVER_SETTING_KEY) applyFolderPhotoCovers(detail.value);
  });
}

// ---------- 原生文件夹图标（批量 iconsForPaths，一次 JXA 进程生成整批） ----------

const NATIVE_ICON_BATCH_SIZE = 128;
const NATIVE_ICON_MAX_ENTRIES = 256;
const NATIVE_ICON_MAX_CHARS = 4 * 1024 * 1024;
const PREFETCH_MAX = 256;
const nativeIcons = new LruCache<string, string | null>(NATIVE_ICON_MAX_ENTRIES, NATIVE_ICON_MAX_CHARS);
const [nativeIconsVersion, setNativeIconsVersion] = createSignal(0);
const nativePending = new Set<string>();
const nativeQueue: string[] = [];
let nativeDraining = false;

export type NativeFolderIconStatus = "pending" | "ready" | "failed";

export function nativeFolderIconUrl(path: string): string | undefined {
  nativeIconsVersion();
  return nativeIcons.get(path) ?? undefined;
}

export function nativeFolderIconStatus(path: string): NativeFolderIconStatus {
  nativeIconsVersion();
  const value = nativeIcons.get(path);
  if (value === undefined) return "pending";
  return value ? "ready" : "failed";
}

function scheduleNativeDrain(): void {
  if (nativeDraining) return;
  nativeDraining = true;
  queueMicrotask(() => void drainNativeQueue());
}

function queueNativeIcon(path: string): void {
  if (!path) return;
  if (nativeIcons.has(path) || nativePending.has(path)) return;
  nativePending.add(path);
  nativeQueue.push(path);
  scheduleNativeDrain();
}

export function ensureNativeFolderIcon(path: string): void {
  queueNativeIcon(path);
}

/** 目录条目加载时按批预取原生文件夹图标，首屏即可直接显示系统图标。 */
export function prefetchNativeFolderIcons(entries: { kind: string; path: string }[]): void {
  let queued = 0;
  for (const entry of entries) {
    if (queued >= PREFETCH_MAX) break;
    if (shouldUseNativeFolderIcon(entry)) {
      queueNativeIcon(entry.path);
      queued++;
    }
  }
}

async function drainNativeQueue(): Promise<void> {
  try {
    while (nativeQueue.length > 0) {
      const batch = nativeQueue.splice(0, NATIVE_ICON_BATCH_SIZE);
      let results: (string | null)[] = [];
      try {
        results = await iconsForPaths(batch);
      } catch {
        results = [];
      }
      batch.forEach((path, index) => {
        const value = appIconSrc(results[index] ?? null) ?? null;
        nativeIcons.set(path, value, path.length + (value?.length ?? 0));
        nativePending.delete(path);
      });
      setNativeIconsVersion((version) => version + 1);
    }
  } finally {
    nativeDraining = false;
    if (nativeQueue.length > 0) scheduleNativeDrain();
  }
}

// ---------- 文件夹照片封面（photoFolderCover -> thumbnail） ----------

const COVER_MAX_ENTRIES = 256;
const COVER_MAX_CHARS = 512 * 1024;
const LOOKUP_MAX_ENTRIES = 128;
const THUMB_MAX_ENTRIES = 256;
type CoverEntry = { url: string | null; settled: boolean };
const coverEntries = new LruCache<string, CoverEntry>(COVER_MAX_ENTRIES, COVER_MAX_CHARS);
const [coverVersion, setCoverVersion] = createSignal(0);
const coverPending = new Set<string>();

const coverLookupCache = new LruCache<string, Promise<PhotoCover | null>>(LOOKUP_MAX_ENTRIES, 128 * 1024);
const thumbCache = new LruCache<string, Promise<string | null>>(THUMB_MAX_ENTRIES, 256 * 1024);

export function folderCoverUrl(key: string): string | undefined {
  coverVersion();
  return coverEntries.get(key)?.url ?? undefined;
}

export function folderCoverSettled(key: string): boolean {
  coverVersion();
  return coverEntries.get(key)?.settled === true;
}

function lookupCover(directory: string, modifiedMs: number | null | undefined): Promise<PhotoCover | null> {
  const key = folderCoverLookupKey(directory, modifiedMs);
  const cached = coverLookupCache.get(key);
  if (cached) return cached;
  const request = photoFolderCover(directory).catch(() => {
    coverLookupCache.delete(key);
    return null;
  });
  coverLookupCache.set(key, request, key.length);
  return request;
}

function loadThumb(
  coverPath: string,
  takenAt: string | null | undefined,
  pixelSize: number,
): Promise<string | null> {
  const key = folderThumbCacheKey(coverPath, takenAt, pixelSize);
  const cached = thumbCache.get(key);
  if (cached) return cached;
  const request = thumbnail(coverPath, pixelSize)
    .then((path) => (path ? convertFileSrc(path) : null))
    .catch(() => {
      thumbCache.delete(key);
      return null;
    });
  thumbCache.set(key, request, key.length);
  return request;
}

export function ensureFolderCover(
  key: string,
  directory: string,
  modifiedMs: number | null | undefined,
  pixelSize: number,
): void {
  if (!key || coverEntries.has(key) || coverPending.has(key)) return;
  coverPending.add(key);
  const request = (async () => {
    const cover = await lookupCover(directory, modifiedMs);
    if (!cover?.path) return null;
    return loadThumb(cover.path, cover.takenAt, pixelSize);
  })()
    .catch(() => null)
    .then((url) => {
      coverPending.delete(key);
      coverEntries.set(key, { url, settled: true }, key.length + (url?.length ?? 0));
      setCoverVersion((version) => version + 1);
      return url;
    });
  void request;
}

export { folderCoverCacheKey };
