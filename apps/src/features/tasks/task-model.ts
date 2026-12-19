import type { TaskKind, TaskSnapshot, TaskStatus } from "../../lib/ipc";

/** 任务是否还没结束（排队、运行或暂停中）。 */
export function isActiveTask(task: Pick<TaskSnapshot, "status">): boolean {
  return task.status === "queued" || task.status === "running" || task.status === "paused";
}

/** 任务是否已经进入终态（完成、取消、失败或已撤销）。 */
export function isTerminalTask(task: Pick<TaskSnapshot, "status">): boolean {
  return task.status === "completed" || task.status === "cancelled" || task.status === "failed" || task.status === "undone";
}

/** 进度比例，0 到 1；总数未知时返回 0。 */
export function taskProgress(task: Pick<TaskSnapshot, "completed" | "total">): number {
  if (task.total <= 0) return 0;
  return Math.min(1, Math.max(0, task.completed / task.total));
}

export function taskKindLabelKey(kind: TaskKind): string {
  if (kind === "copy") return "tasks.literal.025";
  if (kind === "move") return "tasks.literal.026";
  return "tasks.literal.027";
}

export function taskStatusLabelKey(status: TaskStatus): string {
  switch (status) {
    case "queued":
      return "tasks.literal.004";
    case "running":
      return "tasks.literal.005";
    case "paused":
      return "tasks.literal.007";
    case "completed":
      return "tasks.status.completed";
    case "cancelled":
      return "tasks.status.cancelled";
    case "failed":
      return "tasks.literal.067";
    case "undone":
      return "tasks.literal.017";
  }
}

export function countActiveTasks(tasks: TaskSnapshot[]): number {
  return tasks.filter(isActiveTask).length;
}

/** 最新任务排在最前面；同一毫秒入队时按 id 倒序保持稳定。 */
export function sortTasksNewestFirst(tasks: TaskSnapshot[]): TaskSnapshot[] {
  return [...tasks].sort((a, b) => b.createdAtMs - a.createdAtMs || b.id.localeCompare(a.id));
}
