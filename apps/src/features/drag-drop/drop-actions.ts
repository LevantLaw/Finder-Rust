// 系统级文件拖放：拖出走原生 NSDraggingSession，拖入/内部拖放统一走 Tauri 的 drag-drop 事件。
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  enqueueTaskWithConflicts,
  internalDragSource,
  listDir,
  startFileDrag,
  startTask,
  type FileEntry,
} from "../../lib/ipc";
import {
  dragPositionToClient,
  insertionForY,
  parentDir,
  resolveDrop,
  type DropInsertion,
  type DropRowRect,
} from "./drop-policy";

/** 拖到侧栏「常用位置」空白处或某一行上时，通知 Sidebar 把这些目录固定上去。 */
export const PIN_PATHS_EVENT = "sidebar-pin-paths";
/** 拖到侧栏常用位置行上时，通知 Sidebar 调整固定项顺序；detail.handled 表示已处理。 */
export const REORDER_FAVORITE_EVENT = "sidebar-reorder-favorite";
/** 拖到侧栏自定义分组上时，通知 Sidebar 把目录加入分组。 */
export const GROUP_PATHS_EVENT = "sidebar-group-paths";

export type DropRunner = (
  kind: "copy" | "move",
  sources: string[],
  destDir: string,
) => Promise<unknown>;

export type PinPathsDetail = {
  paths: string[];
  targetToken?: string | null;
  after?: boolean;
};

let dropRunner: DropRunner | null = null;
let hovered: HTMLElement | null = null;
let indicatorRow: HTMLElement | null = null;
let indicatorClass: "drop-before" | "drop-after" | null = null;
let indicatorEmpty: HTMLElement | null = null;

/** App 注册当前窗格的任务执行器，让拖放也能走冲突对话框。 */
export function setDropRunner(runner: DropRunner | null): void {
  dropRunner = runner;
}

/** 视图里的条目开始拖拽：选中的条目一起拖，否则只拖当前条目。 */
export function startEntryDrag(e: DragEvent, entry: FileEntry, selectedPaths: string[]): void {
  const paths = selectedPaths.includes(entry.path) ? selectedPaths : [entry.path];
  e.preventDefault();
  void startFileDrag(paths, e.clientX, e.clientY, parentDir(entry.path)).catch(() => undefined);
}

/** 侧栏固定文件夹拖出到其他应用，同时可用于在应用内移动该目录。 */
export function startPinnedDrag(e: DragEvent, path: string): void {
  e.preventDefault();
  void startFileDrag([path], e.clientX, e.clientY, parentDir(path)).catch(() => undefined);
}

type DropTarget = {
  el: HTMLElement;
  dir?: string;
  pin?: boolean;
  pinInsertion?: DropInsertion | null;
  favoriteToken?: string;
  after?: boolean;
  groupId?: string;
};

type FavoriteRow = DropRowRect & { el: HTMLElement };

function favoriteRows(container: HTMLElement): FavoriteRow[] {
  const rows: FavoriteRow[] = [];
  for (const el of Array.from(container.querySelectorAll<HTMLElement>("[data-favorite-token]"))) {
    const token = el.dataset.favoriteToken;
    if (!token) continue;
    const rect = el.getBoundingClientRect();
    rows.push({ token, top: rect.top, height: rect.height, el });
  }
  return rows;
}

function dropTargetAt(x: number, y: number): DropTarget | null {
  const element = document.elementFromPoint(x, y) as HTMLElement | null;
  if (!element) return null;
  const favorite = element.closest<HTMLElement>("[data-favorite-token]");
  if (favorite) {
    const rect = favorite.getBoundingClientRect();
    return {
      favoriteToken: favorite.dataset.favoriteToken,
      after: y >= rect.top + rect.height / 2,
      el: favorite,
    };
  }
  const dirElement = element.closest<HTMLElement>("[data-drop-dir]");
  if (dirElement) return { dir: dirElement.dataset.dropDir, el: dirElement };
  const groupElement = element.closest<HTMLElement>("[data-drop-group]");
  if (groupElement) return { groupId: groupElement.dataset.dropGroup, el: groupElement };
  const pinElement = element.closest<HTMLElement>("[data-drop-pin]");
  if (pinElement) {
    return {
      pin: true,
      el: pinElement,
      pinInsertion: insertionForY(favoriteRows(pinElement), y),
    };
  }
  return null;
}

function setHover(element: HTMLElement | null): void {
  if (hovered === element) return;
  hovered?.classList.remove("drop-hover");
  hovered = element;
  hovered?.classList.add("drop-hover");
}

function setDropIndicator(
  row: HTMLElement | null,
  lineClass: "drop-before" | "drop-after" | null,
  empty: HTMLElement | null,
): void {
  if (indicatorRow === row && indicatorClass === lineClass && indicatorEmpty === empty) return;
  indicatorRow?.classList.remove("drop-before", "drop-after");
  indicatorRow = null;
  indicatorClass = null;
  indicatorEmpty?.classList.remove("drop-empty");
  indicatorEmpty = null;
  if (row && lineClass) {
    indicatorRow = row;
    indicatorClass = lineClass;
    row.classList.add(lineClass);
  }
  if (empty) {
    indicatorEmpty = empty;
    empty.classList.add("drop-empty");
  }
}

function updateDropIndicator(target: DropTarget | null): void {
  if (!target) {
    setDropIndicator(null, null, null);
    return;
  }
  if (target.favoriteToken) {
    setDropIndicator(target.el, target.after ? "drop-after" : "drop-before", null);
    return;
  }
  if (target.pin) {
    const insertion = target.pinInsertion ?? null;
    if (!insertion) {
      setDropIndicator(null, null, target.el);
      return;
    }
    const row = favoriteRows(target.el).find((candidate) => candidate.token === insertion.token);
    if (row) {
      setDropIndicator(row.el, insertion.after ? "drop-after" : "drop-before", null);
    } else {
      setDropIndicator(null, null, target.el);
    }
    return;
  }
  setDropIndicator(null, null, null);
}

function clearDropFeedback(): void {
  setHover(null);
  setDropIndicator(null, null, null);
}

async function dropInto(destDir: string, paths: string[], sourceDir?: string): Promise<void> {
  const resolved = resolveDrop(paths, destDir, sourceDir);
  if (resolved.action === "none") return;
  const kind = resolved.action === "move" ? "move" : "copy";
  try {
    if (dropRunner) {
      await dropRunner(kind, resolved.paths, destDir);
    } else {
      const id = await enqueueTaskWithConflicts(kind, resolved.paths, destDir, "keepBoth", []);
      await startTask(id);
    }
    window.dispatchEvent(new Event("tasks-changed"));
  } catch {
    // 入队失败时不改动界面，用户可以重试。
  }
}

async function pinDropped(
  paths: string[],
  targetToken: string | null = null,
  after = true,
): Promise<void> {
  const directories: string[] = [];
  for (const path of paths) {
    if (!path.startsWith("/")) continue;
    const isDirectory = await listDir(path, { limit: 1 })
      .then(() => true)
      .catch(() => false);
    if (isDirectory) directories.push(path);
  }
  if (directories.length > 0) {
    window.dispatchEvent(
      new CustomEvent<PinPathsDetail>(PIN_PATHS_EVENT, {
        detail: { paths: directories, targetToken, after },
      }),
    );
  }
}

function tryReorderFavorite(
  paths: string[],
  targetToken: string | null,
  after: boolean,
): boolean {
  const detail = { paths, targetToken, after, handled: false };
  window.dispatchEvent(new CustomEvent(REORDER_FAVORITE_EVENT, { detail }));
  return detail.handled;
}

/** 监听当前 webview 的系统拖放事件；返回取消监听的函数。 */
export async function installFileDropHandler(): Promise<() => void> {
  return getCurrentWebview().onDragDropEvent((event) => {
    const payload = event.payload;
    if (payload.type === "leave") {
      clearDropFeedback();
      return;
    }
    const point = dragPositionToClient(
      payload.position,
      navigator.platform || navigator.userAgent,
      window.devicePixelRatio || 1,
    );
    const target = dropTargetAt(point.x, point.y);
    if (payload.type === "enter" || payload.type === "over") {
      setHover(target?.el ?? null);
      updateDropIndicator(target);
      return;
    }
    clearDropFeedback();
    if (!target) return;
    void (async () => {
      const sourceDir = (await internalDragSource(payload.paths).catch(() => null)) ?? undefined;
      if (target.favoriteToken) {
        if (tryReorderFavorite(payload.paths, target.favoriteToken, target.after === true)) return;
        await pinDropped(payload.paths, target.favoriteToken, target.after === true);
        return;
      }
      if (target.groupId) {
        window.dispatchEvent(
          new CustomEvent(GROUP_PATHS_EVENT, {
            detail: { groupId: target.groupId, paths: payload.paths },
          }),
        );
        return;
      }
      if (target.pin) {
        const targetToken = target.pinInsertion?.token ?? null;
        const after = target.pinInsertion?.after ?? true;
        if (tryReorderFavorite(payload.paths, targetToken, after)) return;
        await pinDropped(payload.paths, targetToken, after);
        return;
      }
      if (target.dir) await dropInto(target.dir, payload.paths, sourceDir);
    })();
  });
}
