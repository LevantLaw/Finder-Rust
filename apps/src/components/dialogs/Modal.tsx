import { Show, type JSX } from "solid-js";

type Props = {
  open: boolean;
  title: string;
  onClose: () => void;
  children: JSX.Element;
  footer?: JSX.Element;
  wide?: boolean;
};

/** 共享弹窗外壳：遮罩、标题栏与底部按钮区；按 Esc 关闭。 */
export function Modal(props: Props) {
  return (
    <Show when={props.open}>
      <div class="modal-backdrop" onClick={(e) => e.target === e.currentTarget && props.onClose()}>
        <div
          class="modal"
          classList={{ "modal-wide": props.wide }}
          role="dialog"
          aria-modal="true"
          aria-label={props.title}
          onKeyDown={(e) => e.key === "Escape" && props.onClose()}
          tabIndex={-1}
        >
          <header class="modal-header">{props.title}</header>
          <div class="modal-body">{props.children}</div>
          <footer class="modal-footer">{props.footer}</footer>
        </div>
      </div>
    </Show>
  );
}
