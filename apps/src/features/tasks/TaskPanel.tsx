import { For, Show, createSignal } from "solid-js";
import { t } from "../../i18n";
import {
  cancelTask,
  errorText,
  pauseTask,
  resumeTask,
  retryTask,
  startTask,
  undoTask,
  type TaskSnapshot,
} from "../../lib/ipc";
import { Modal } from "../../components/dialogs/Modal";
import {
  isActiveTask,
  sortTasksNewestFirst,
  taskKindLabelKey,
  taskProgress,
  taskStatusLabelKey,
} from "./task-model";

type Props = {
  open: boolean;
  tasks: TaskSnapshot[];
  onClose: () => void;
  onRefresh: () => void | Promise<void>;
};

/** 任务面板：显示进行中的复制/移动/删除任务和本次会话历史，支持暂停、继续、取消、重试与撤销。 */
export function TaskPanel(props: Props) {
  const [error, setError] = createSignal<string>();
  const ordered = () => sortTasksNewestFirst(props.tasks);

  async function run(action: () => Promise<void>) {
    setError(undefined);
    try {
      await action();
      await props.onRefresh();
    } catch (err) {
      setError(errorText(err));
    }
  }

  const retry = (id: string) =>
    run(async () => {
      await retryTask(id);
      await startTask(id);
    });

  const undo = (id: string) =>
    run(async () => {
      await undoTask(id);
      window.dispatchEvent(new Event("tasks-changed"));
    });

  const fileLabel = (target: string) => target.split("/").pop() ?? target;

  return (
    <Modal
      open={props.open}
      title={t("tasks.literal.000")}
      onClose={props.onClose}
      wide
      footer={
        <button class="btn" onClick={() => props.onClose()}>
          {t("dialog.close")}
        </button>
      }
    >
      <p class="task-note">{t("tasks.literal.002")}</p>
      <Show when={error()}>
        <p class="task-error">{error()}</p>
      </Show>
      <Show
        when={ordered().length > 0}
        fallback={<p class="task-empty">{t("tasks.literal.065")}</p>}
      >
        <div class="task-history-head">
          <span>{t("tasks.literal.001")}</span>
          <span class="task-history-count">{t("tasks.history-count", ordered().length)}</span>
        </div>
        <div class="task-list">
          <For each={ordered()}>
            {(task) => (
              <div class="task-row" classList={{ active: isActiveTask(task) }}>
                <div class="task-head">
                  <span class="task-title">{t(taskKindLabelKey(task.kind), task.total)}</span>
                  <span class="task-status" classList={{ failed: task.status === "failed" }}>
                    {t(taskStatusLabelKey(task.status))}
                  </span>
                </div>
                <div class="task-progress" aria-hidden="true">
                  <div class="task-progress-bar" style={{ width: `${Math.round(taskProgress(task) * 100)}%` }} />
                </div>
                <div class="task-meta">
                  <span>{t("tasks.item-count", task.completed, task.total)}</span>
                  <Show when={task.skipped > 0}>
                    <span>{t("tasks.literal.023")} {task.skipped}</span>
                  </Show>
                  <Show when={task.failed > 0}>
                    <span class="task-failed-count">{t("tasks.progress.failed", task.failed)}</span>
                  </Show>
                </div>
                <Show when={task.destDir}>
                  {(dest) => <div class="task-dest">{t("tasks.destination", dest())}</div>}
                </Show>
                <Show when={task.failures.length > 0}>
                  <div class="task-failures">
                    <div class="task-failures-title">{t("tasks.panel.failures")}</div>
                    <For each={task.failures}>
                      {(failure) => (
                        <div class="task-failure">
                          <span class="task-failure-name">{fileLabel(failure.path)}</span>
                          <span class="task-failure-message">{failure.message}</span>
                        </div>
                      )}
                    </For>
                  </div>
                </Show>
                <div class="task-actions">
                  <Show when={task.status === "running" || task.status === "queued"}>
                    <button class="btn task-btn" onClick={() => void run(() => pauseTask(task.id))}>
                      {t("tasks.literal.018")}
                    </button>
                  </Show>
                  <Show when={task.status === "paused"}>
                    <button class="btn task-btn" onClick={() => void run(() => resumeTask(task.id))}>
                      {t("operation.resume")}
                    </button>
                  </Show>
                  <Show when={isActiveTask(task)}>
                    <button class="btn task-btn" onClick={() => void run(() => cancelTask(task.id))}>
                      {t("tasks.literal.062")}
                    </button>
                  </Show>
                  <Show when={task.status === "failed" && task.failed > 0}>
                    <button class="btn task-btn" onClick={() => void retry(task.id)}>
                      {t("operation.retry")}
                    </button>
                  </Show>
                  <Show when={task.canUndo}>
                    <button class="btn task-btn" onClick={() => void undo(task.id)}>
                      {t("tasks.literal.015")}
                    </button>
                  </Show>
                </div>
              </div>
            )}
          </For>
        </div>
      </Show>
    </Modal>
  );
}
