// 应用原生图标的批量加载缓存：组件读取 appIconUrl 时自动响应更新。
import { createSignal } from "solid-js";
import { appIconSrc, iconsForPaths } from "../../lib/ipc";
import { LruCache } from "../../lib/lru-cache";

const MAX_ENTRIES = 128;
const MAX_CHARS = 4 * 1024 * 1024;
const cache = new LruCache<string, string | null>(MAX_ENTRIES, MAX_CHARS);
const [version, setVersion] = createSignal(0);

const queue = new Set<string>();
const pending = new Set<string>();
let scheduled = false;

const isAppPath = (path: string) => path.toLowerCase().endsWith(".app");

export function appIconUrl(path: string): string | undefined {
  version();
  return cache.get(path) ?? undefined;
}

export function ensureAppIcons(paths: string[]): void {
  let added = false;
  for (const path of paths) {
    if (!path || !isAppPath(path)) continue;
    if (cache.has(path) || pending.has(path) || queue.has(path)) continue;
    queue.add(path);
    pending.add(path);
    added = true;
  }
  if (!added || scheduled) return;
  scheduled = true;
  queueMicrotask(() => {
    scheduled = false;
    const batch = [...queue];
    queue.clear();
    if (batch.length === 0) return;
    void iconsForPaths(batch)
      .then((results) => {
        batch.forEach((path, index) => {
          const value = appIconSrc(results[index] ?? null) ?? null;
          cache.set(path, value, path.length + (value?.length ?? 0));
        });
        setVersion((value) => value + 1);
      })
      .catch(() => {
        for (const path of batch) cache.set(path, null, path.length);
        setVersion((value) => value + 1);
      })
      .finally(() => {
        for (const path of batch) pending.delete(path);
      });
  });
}
