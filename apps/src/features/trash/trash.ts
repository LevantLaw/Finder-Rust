/** 废纸篓哨兵路径，与 Rust 侧 SYSTEM_TRASH_PATH 保持一致。 */
export const TRASH_PATH = "__system_trash__";

export function isTrashPath(path: string): boolean {
  return path === TRASH_PATH;
}

/** 路径最后一段作为显示名。 */
export function entryDisplayName(path: string): string {
  return path.split("/").filter(Boolean).pop() ?? path;
}

/** 确认文案里的对象：单个用引号包住名字，多个显示选中数量。 */
export function selectionSubject(
  names: string[],
  quote: (name: string) => string,
  selected: (count: number) => string,
): string {
  return names.length === 1 ? quote(names[0] ?? "") : selected(names.length);
}
