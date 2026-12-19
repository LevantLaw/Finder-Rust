import { createSignal } from "solid-js";
import { t } from "../../i18n";
import { Modal } from "./Modal";
import { Select } from "../select/Select";

export type CompressOptions = { format: "zip" | "tarGz"; level: "fast" | "normal" | "small"; password: string };

type Props = {
  open: boolean;
  defaultName: string;
  onConfirm: (name: string, options: CompressOptions) => void;
  onCancel: () => void;
};

export function CompressDialog(props: Props) {
  const [name, setName] = createSignal(props.defaultName);
  const [format, setFormat] = createSignal<CompressOptions["format"]>("zip");
  const [level, setLevel] = createSignal<CompressOptions["level"]>("normal");
  const [password, setPassword] = createSignal("");

  return (
    <Modal
      open={props.open}
      title={t("ui.354")}
      onClose={props.onCancel}
      footer={
        <>
          <button class="btn" onClick={props.onCancel}>
            {t("settings.cancel")}
          </button>
          <button
            class="btn btn-primary"
            disabled={name().trim().length === 0}
            onClick={() => props.onConfirm(name().trim(), { format: format(), level: level(), password: password() })}
          >
            {t("ui.354")}
          </button>
        </>
      }
    >
      <label class="modal-field">
        {t("p2.fileName")}
        <input class="modal-input" value={name()} onInput={(e) => setName(e.currentTarget.value)} />
      </label>
      <div class="modal-field">
        {t("disk.format")}
        <Select
          value={format()}
          options={[
            { value: "zip", label: "ZIP" },
            { value: "tarGz", label: "tar.gz" },
          ]}
          onChange={(value) => setFormat(value as CompressOptions["format"])}
        />
      </div>
      <div class="modal-field">
        {t("ui.486")}
        <Select
          value={level()}
          options={[
            { value: "fast", label: t("p2.fast") },
            { value: "normal", label: t("file_grid.layout.standard") },
            { value: "small", label: t("p2.smaller") },
          ]}
          onChange={(value) => setLevel(value as CompressOptions["level"])}
        />
      </div>
      <label class="modal-field">
        {t("ui.488")}
        <input class="modal-input" type="password" value={password()} onInput={(e) => setPassword(e.currentTarget.value)} />
      </label>
    </Modal>
  );
}
