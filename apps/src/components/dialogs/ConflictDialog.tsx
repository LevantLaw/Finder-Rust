import { createSignal } from "solid-js";
import { t } from "../../i18n";
import type { ConflictAction } from "../../lib/ipc";
import { Modal } from "./Modal";

type Props = {
  open: boolean;
  sourceName: string;
  destPath: string;
  onChoose: (action: ConflictAction, applyToRemaining: boolean) => void;
  onCancel: () => void;
};

/** 复制/移动/解压遇到同名目标时的选择：跳过、两者都留、替换、仅替换较旧文件。 */
export function ConflictDialog(props: Props) {
  const [applyToRemaining, setApplyToRemaining] = createSignal(false);
  const choose = (action: ConflictAction) => props.onChoose(action, applyToRemaining());

  return (
    <Modal
      open={props.open}
      title={t("dialog.conflict.title")}
      onClose={props.onCancel}
      footer={
        <>
          <label class="modal-check">
            <input
              type="checkbox"
              checked={applyToRemaining()}
              onChange={(e) => setApplyToRemaining(e.currentTarget.checked)}
            />
            {t("dialog.conflict.applyRemaining")}
          </label>
          <button class="btn" onClick={() => props.onCancel()}>
            {t("dialog.cancel")}
          </button>
          <button class="btn" onClick={() => choose("skip")}>
            {t("conflict.Skip")}
          </button>
          <button class="btn" onClick={() => choose("keepBoth")}>
            {t("dialog.conflict.keepBoth")}
          </button>
          <button class="btn" onClick={() => choose("replaceOlder")}>
            {t("dialog.conflict.replaceOlder")}
          </button>
          <button class="btn btn-danger" onClick={() => choose("replace")}>
            {t("ui.298")}
          </button>
        </>
      }
    >
      <p>{t("p2.conflictMessage", props.sourceName, props.destPath)}</p>
    </Modal>
  );
}
