// 状态栏的纯逻辑：项数汇总、磁盘容量格式化与位置匹配。
import type { FileEntry } from "../../lib/ipc";

/** 磁盘容量按 1000 进位，最多两位小数。 */
export function formatDriveSize(bytes: number): string {
  if (bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB", "PB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit++;
  }
  return `${Math.round(value * 100) / 100} ${units[unit]}`;
}

/** 找出包含 path 的最长根路径（磁盘卷或网络挂载点）；根「/」匹配所有绝对路径。 */
export function matchRoot<T extends { root: string }>(path: string, candidates: readonly T[]): T | undefined {
  const normalized = path.replace(/\/+$/, "") || "/";
  let best: T | undefined;
  for (const candidate of candidates) {
    const root = candidate.root.replace(/\/+$/, "") || "/";
    const within = root === "/" ? normalized.startsWith("/") : normalized === root || normalized.startsWith(`${root}/`);
    if (within && (!best || candidate.root.length > best.root.length)) best = candidate;
  }
  return best;
}

export type SelectionSummary =
  | { kind: "total"; count: number }
  | { kind: "selected"; count: number; bytes?: number };

/** 选中项汇总：无选中显示总数；选中含文件夹只给项数；否则附带文件总大小。 */
export function summarizeSelection(
  total: number,
  selected: readonly Pick<FileEntry, "kind" | "size">[],
): SelectionSummary {
  if (selected.length === 0) return { kind: "total", count: total };
  if (selected.some((entry) => entry.kind === "directory")) return { kind: "selected", count: selected.length };
  return {
    kind: "selected",
    count: selected.length,
    bytes: selected.reduce((sum, entry) => sum + Math.max(0, entry.size), 0),
  };
}
