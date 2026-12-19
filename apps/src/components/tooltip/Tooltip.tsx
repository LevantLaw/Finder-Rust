import { Show, type JSX } from "solid-js";

/** 自绘 tooltip：悬停/聚焦立即显示，可附带 Menlo 字体的快捷键胶囊。 */
export function Tooltip(props: { label: string; shortcut?: string; children: JSX.Element }) {
  return (
    <span class="tip-wrap">
      {props.children}
      <span class="tip-bubble" role="tooltip">
        {props.label}
        <Show when={props.shortcut}>{(key) => <kbd class="tip-shortcut">{key()}</kbd>}</Show>
      </span>
    </span>
  );
}
