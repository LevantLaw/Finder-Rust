// 图标 base64 到 data URL 的转换，并对相同 base64 复用同一字符串，避免重复拼接与长期累积。
import { LruCache } from "./lru-cache.ts";

const MAX_ENTRIES = 128;
const MAX_CHARS = 4 * 1024 * 1024;
const interned = new LruCache<string, string>(MAX_ENTRIES, MAX_CHARS);

/** 把 Rust 返回的 PNG base64 转成 `<img>` 可直接使用的 data URL。 */
export function appIconSrc(base64?: string | null): string | undefined {
  if (!base64) return undefined;
  const cached = interned.get(base64);
  if (cached !== undefined) return cached;
  const src = `data:image/png;base64,${base64}`;
  interned.set(base64, src, base64.length + src.length);
  return src;
}
