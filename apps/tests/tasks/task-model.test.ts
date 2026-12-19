import { test } from "node:test";
import assert from "node:assert/strict";
import {
  countActiveTasks,
  isActiveTask,
  isTerminalTask,
  sortTasksNewestFirst,
  taskKindLabelKey,
  taskProgress,
  taskStatusLabelKey,
} from "../../src/features/tasks/task-model.ts";
import type { TaskSnapshot } from "../../src/lib/ipc.ts";

function task(patch: Partial<TaskSnapshot>): TaskSnapshot {
  return {
    id: "task-1",
    kind: "copy",
    status: "running",
    total: 4,
    completed: 1,
    skipped: 0,
    failed: 0,
    canUndo: false,
    failures: [],
    completedPaths: [],
    createdAtMs: 1,
    ...patch,
  };
}

test("task-model: 进度按完成数计算并限制在 0 到 1", () => {
  assert.equal(taskProgress({ completed: 1, total: 4 }), 0.25);
  assert.equal(taskProgress({ completed: 9, total: 4 }), 1);
  assert.equal(taskProgress({ completed: 0, total: 0 }), 0);
});

test("task-model: 活跃与终态状态划分", () => {
  for (const status of ["queued", "running", "paused"] as const) {
    assert.equal(isActiveTask({ status }), true);
    assert.equal(isTerminalTask({ status }), false);
  }
  for (const status of ["completed", "cancelled", "failed", "undone"] as const) {
    assert.equal(isActiveTask({ status }), false);
    assert.equal(isTerminalTask({ status }), true);
  }
});

test("task-model: 标签 key 与排序、活跃计数", () => {
  assert.equal(taskKindLabelKey("copy"), "tasks.literal.025");
  assert.equal(taskKindLabelKey("move"), "tasks.literal.026");
  assert.equal(taskKindLabelKey("trash"), "tasks.literal.027");
  assert.equal(taskStatusLabelKey("completed"), "tasks.status.completed");
  assert.equal(taskStatusLabelKey("cancelled"), "tasks.status.cancelled");
  assert.equal(taskStatusLabelKey("failed"), "tasks.literal.067");
  const tasks = [
    task({ id: "a", createdAtMs: 10 }),
    task({ id: "b", createdAtMs: 20, status: "completed" }),
    task({ id: "c", createdAtMs: 30, status: "paused" }),
  ];
  assert.equal(countActiveTasks(tasks), 2);
  assert.deepEqual(
    sortTasksNewestFirst(tasks).map((item) => item.id),
    ["c", "b", "a"],
  );
});
