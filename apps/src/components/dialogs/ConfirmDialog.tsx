import { t } from "../../i18n";
import { Modal } from "./Modal";

type Props = {
  open: boolean;
  title: string;
  message: string;
  confirmLabel?: string;
  danger?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
};

export function ConfirmDialog(props: Props) {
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
          <button class={props.danger ? "btn btn-danger" : "btn btn-primary"} onClick={props.onConfirm}>
            {props.confirmLabel ?? t("dialog.confirm")}
          </button>
        </>
      }
    >
      <p>{props.message}</p>
    </Modal>
  );
}
