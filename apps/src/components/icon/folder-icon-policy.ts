// 文件夹图标选择与缓存键的纯逻辑，供组件与测试共用。

/** 除 .app 应用包外，所有目录都使用系统原生文件夹图标。 */
export function isNativeFolderPath(path: string): boolean {
  return path.length > 0 && !path.toLowerCase().endsWith(".app");
}

/** 目录条目走原生图标/照片封面；文件与 .app 应用包保持原有图标逻辑。 */
export function shouldUseNativeFolderIcon(entry: { kind: string; path: string }): boolean {
  return entry.kind === "directory" && isNativeFolderPath(entry.path);
}

/** 封面缩略图的组件级缓存键：目录 + 目录修改时间 + 请求像素尺寸。 */
export function folderCoverCacheKey(
  directory: string,
  modifiedMs: number | null | undefined,
  pixelSize: number,
): string {
  return `${directory}\u0000${modifiedMs ?? ""}\u0000${pixelSize}`;
}

/** 封面查找的缓存键：同一目录同一修改时间只调用一次 photoFolderCover。 */
export function folderCoverLookupKey(directory: string, modifiedMs: number | null | undefined): string {
  return `${directory}\u0000${modifiedMs ?? ""}`;
}

/** 封面缩略图缓存键：按封面文件路径、拍摄时间与请求像素尺寸去重。 */
export function folderThumbCacheKey(
  coverPath: string,
  takenAt: string | null | undefined,
  pixelSize: number,
): string {
  return `${coverPath}\u0000${takenAt ?? ""}\u0000${pixelSize}`;
}

export type FolderIconSource = "cover" | "native" | "fallback";

/** 决定最终展示：开启封面且有封面时优先封面，其次原生图标，最后 SVG 兜底。 */
export function resolveFolderIconSource(state: {
  coversEnabled: boolean;
  coverUrl?: string | null;
  nativeUrl?: string | null;
}): FolderIconSource {
  if (state.coversEnabled && state.coverUrl) return "cover";
  if (state.nativeUrl) return "native";
  return "fallback";
}
