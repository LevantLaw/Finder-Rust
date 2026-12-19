// 拖放落点规则：不能把文件夹拖进自己或子目录，内部拖拽移动，外部拖入复制。

export type DropAction = "copy" | "move" | "none";

/** 去掉末尾斜杠，根目录保持 "/"。 */
export function normalizeDropPath(path: string): string {
  if (path === "/") return "/";
  return path.replace(/\/+$/, "");
}

/** path 是否等于 parent 或位于 parent 之下。 */
export function isSelfOrDescendant(path: string, parent: string): boolean {
  const target = normalizeDropPath(path);
  const base = normalizeDropPath(parent);
  if (target === base) return true;
  if (base === "/") return target.startsWith("/");
  return target.startsWith(`${base}/`);
}

export function parentDir(path: string): string {
  const normalized = normalizeDropPath(path);
  const index = normalized.lastIndexOf("/");
  return index <= 0 ? "/" : normalized.slice(0, index);
}

export type DropRowRect = { token: string; top: number; height: number };
export type DropInsertion = { token: string; after: boolean };

/**
 * 根据各行的 rect 和鼠标 y 计算插入位置。
 * 落在首行中点之上返回首行之前，落在末行中点之下返回末行之后，行间取下一行之前。
 */
export function insertionForY(rows: DropRowRect[], y: number): DropInsertion | null {
  if (rows.length === 0) return null;
  for (const row of rows) {
    if (y < row.top + row.height / 2) return { token: row.token, after: false };
  }
  const last = rows[rows.length - 1]!;
  return { token: last.token, after: true };
}

export type DragPoint = { x: number; y: number };

/**
 * Tauri v2 的拖放位置虽然包成 PhysicalPosition，但 wry 在 macOS/Linux 上
 * 已经返回相对 webview 的逻辑像素；只有 Windows WebView2 需要按 DPR 换算。
 */
export function dragPositionToClient(
  position: DragPoint,
  platform: string,
  devicePixelRatio: number,
): DragPoint {
  if (!/win/i.test(platform)) return { x: position.x, y: position.y };
  const scale = devicePixelRatio > 0 ? devicePixelRatio : 1;
  return { x: position.x / scale, y: position.y / scale };
}

/**
 * 计算一次拖放要执行的动作。
 * sourceDir 为空表示外部拖入（复制）；非空表示应用内拖拽（移动到别的目录，同目录则忽略）。
 */
export function resolveDrop(
  paths: string[],
  destDir: string,
  sourceDir?: string | null,
): { action: DropAction; paths: string[] } {
  const dest = normalizeDropPath(destDir);
  if (!dest.startsWith("/") || paths.length === 0) return { action: "none", paths: [] };
  const valid = paths.filter((path) => path.startsWith("/") && !isSelfOrDescendant(dest, path));
  if (valid.length === 0) return { action: "none", paths: [] };
  if (sourceDir) {
    const moving = valid.filter((path) => parentDir(path) !== dest);
    if (moving.length === 0) return { action: "none", paths: [] };
    return { action: "move", paths: moving };
  }
  return { action: "copy", paths: valid };
}
