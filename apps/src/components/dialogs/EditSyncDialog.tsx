import { t } from "../../i18n";
import { Modal } from "./Modal";

export type EditSyncChoice = "overwriteRemote" | "reloadLocal" | "saveAsCopy";

type Props = {
  open: boolean;
  fileName: string;
  onChoose: (choice: EditSyncChoice) => void;
  onCancel: () => void;
};

/** 远程文件在本地编辑后，远端也被改动时的同步选择。 */
export function EditSyncDialog(props: Props) {
  return (
    <Modal
      open={props.open}
      title={t("dialog.editSync.title")}
      onClose={props.onCancel}
      footer={
        <>
          <button class="btn" onClick={() => props.onChoose("reloadLocal")}>
            {t("p2.reloadRemote")}
          </button>
          <button class="btn" onClick={() => props.onChoose("saveAsCopy")}>
            {t("p2.saveAsCopy")}
          </button>
          <button class="btn btn-primary" onClick={() => props.onChoose("overwriteRemote")}>
            {t("p2.overwriteRemote")}
          </button>
        </>
      }
    >
      <p>{t("p2.editSyncMessage", props.fileName)}</p>
    </Modal>
  );
}
