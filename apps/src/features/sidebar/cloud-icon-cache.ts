// 云盘位置条目的原生应用图标缓存：按路径去重，加载失败时回退到 glyph。
import { createSignal } from "solid-js";
import { appIconSrc, applicationPathForBundleId, iconForPath } from "../../lib/ipc";
import { LruCache } from "../../lib/lru-cache";
import { cloudServiceFor, type CloudService } from "./sidebar-model";

const APP_TARGETS: Record<Exclude<CloudService, "cloud">, { bundleId: string; fallbackPath: string }> = {
  icloud: {
    bundleId: "com.apple.finder.Open-iCloudDrive",
    fallbackPath: "/System/Library/CoreServices/Finder.app/Contents/Applications/iCloud Drive.app",
  },
  onedrive: {
    bundleId: "com.microsoft.OneDrive",
    fallbackPath: "/Applications/OneDrive.app",
  },
  "google-drive": {
    bundleId: "com.google.drivefs.finderhelper",
    fallbackPath: "/Applications/Google Drive.app",
  },
  dropbox: {
    bundleId: "com.dropbox.Dropbox",
    fallbackPath: "/Applications/Dropbox.app",
  },
};

const cache = new LruCache<string, string | null>(64, 1024 * 1024);
const [version, setVersion] = createSignal(0);
const pending = new Set<string>();

export function cloudIconUrl(path: string): string | undefined {
  version();
  return cache.get(path) ?? undefined;
}

export function ensureCloudIcon(item: { label?: string | null; path?: string | null }): void {
  const path = item.path;
  if (!path || cache.has(path) || pending.has(path)) return;
  pending.add(path);
  void (async () => {
    let src: string | null = null;
    try {
      const service = cloudServiceFor(item);
      if (service !== "cloud") {
        const target = APP_TARGETS[service];
        const appPath =
          (await applicationPathForBundleId(target.bundleId).catch(() => null)) ?? target.fallbackPath;
        let base64 = await iconForPath(appPath).catch(() => null);
        if (!base64 && appPath !== target.fallbackPath) {
          base64 = await iconForPath(target.fallbackPath).catch(() => null);
        }
        src = appIconSrc(base64) ?? null;
      }
    } catch {
      src = null;
    } finally {
      cache.set(path, src, path.length + (src?.length ?? 0));
      setVersion((value) => value + 1);
      pending.delete(path);
    }
  })();
}
