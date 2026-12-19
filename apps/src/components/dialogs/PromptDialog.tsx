import { createEffect, createSignal } from "solid-js";
import { t } from "../../i18n";
import { Modal } from "./Modal";
import { promptSubmitValue } from "./prompt";

type Props = {
  open: boolean;
  title: string;
  initialValue?: string;
  confirmLabel?: string;
  onConfirm: (value: string) => void;
  onCancel: () => void;
};

/** 单行输入弹窗：打开时聚焦并全选，Enter 确认，Esc 取消，空值不提交。 */
export function PromptDialog(props: Props) {
  const [value, setValue] = createSignal("");
  let input: HTMLInputElement | undefined;

  createEffect(() => {
    if (!props.open) return;
    setValue(props.initialValue ?? "");
    queueMicrotask(() => {
      input?.focus();
      input?.select();
    });
  });

  const submit = () => {
    const next = promptSubmitValue(value());
    if (next == null) return;
    props.onConfirm(next);
  };

  return (
    <Modal
      open={props.open}
      title={props.title}
      onClose={props.onCancel}
      footer={
        <>
          <button class="btn" onClick={props.onCancel}>
            {t("settings.cancel")}
          </button>
          <button class="btn btn-primary" disabled={promptSubmitValue(value()) == null} onClick={submit}>
            {props.confirmLabel ?? t("dialog.confirm")}
          </button>
        </>
      }
    >
      <input
        ref={input}
        class="modal-input"
        value={value()}
        onInput={(e) => setValue(e.currentTarget.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            submit();
          }
        }}
      />
    </Modal>
  );
}
