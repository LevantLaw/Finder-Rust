import { createSignal } from "solid-js";
import { t } from "../../i18n";
import { Modal } from "./Modal";

type Props = {
  open: boolean;
  title?: string;
  confirmLabel?: string;
  onConfirm: (password: string) => void;
  onCancel: () => void;
};

export function PasswordDialog(props: Props) {
  const [password, setPassword] = createSignal("");
  return (
    <Modal
      open={props.open}
      title={props.title ?? t("ui.511")}
      onClose={props.onCancel}
      footer={
        <>
          <button class="btn" onClick={props.onCancel}>
            {t("settings.cancel")}
          </button>
          <button
            class="btn btn-primary"
            disabled={password().length === 0}
            onClick={() => props.onConfirm(password())}
          >
            {props.confirmLabel ?? t("dialog.confirm")}
          </button>
        </>
      }
    >
      <input
        class="modal-input"
        type="password"
        autofocus
        value={password()}
        onInput={(e) => setPassword(e.currentTarget.value)}
        onKeyDown={(e) => e.key === "Enter" && password().length > 0 && props.onConfirm(password())}
      />
    </Modal>
  );
}
