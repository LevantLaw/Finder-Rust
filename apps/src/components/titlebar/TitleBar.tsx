// 自绘 44px 标题栏（跨整窗宽度）：左侧留出系统红绿灯，右侧是窗格布局按钮。
import { Show } from "solid-js";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { t } from "../../i18n";
import { PaneLayoutButton, type PaneLayout } from "../../features/panes/PaneLayout";

type Props = {
  paneLayout: PaneLayout;
  onPaneLayout: (layout: PaneLayout) => void;
  onOpenTasks?: () => void;
  tasksOpen?: boolean;
  activeTaskCount?: number;
};

export function TitleBar(props: Props) {
  const toggleZoom = (e: MouseEvent) => {
    // 双击按钮不触发窗口缩放，只认标题栏空白处。
    if ((e.target as HTMLElement | null)?.closest("button")) return;
    void getCurrentWindow()
      .toggleMaximize()
      .catch(() => undefined);
  };
  return (
    <div class="titlebar" data-tauri-drag-region onDblClick={toggleZoom}>
      <div class="titlebar-drag" data-tauri-drag-region />
      <div class="titlebar-actions">
        <Show when={props.onOpenTasks}>
          <button
            class="titlebar-btn titlebar-task-btn"
            classList={{ active: props.tasksOpen }}
            title={t("tasks.literal.000")}
            aria-label={t("tasks.literal.000")}
            onClick={() => props.onOpenTasks?.()}
          >
            <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden="true">
              <path
                d="M5 6h14M5 12h14M5 18h9"
                fill="none"
                stroke="currentColor"
                stroke-width="1.6"
                stroke-linecap="round"
              />
            </svg>
            <Show when={(props.activeTaskCount ?? 0) > 0}>
              <span class="titlebar-badge">{props.activeTaskCount}</span>
            </Show>
          </button>
        </Show>
        <PaneLayoutButton layout={props.paneLayout} onSelect={props.onPaneLayout} />
      </div>
    </div>
  );
}
