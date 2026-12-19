import { Index, Show, Switch, Match, createEffect, createSignal, onCleanup } from "solid-js";
import { t } from "../../i18n";
import {
  errorText,
  executeBatchRename,
  previewBatchRename,
  undoBatchRename,
  type BatchRenameOptions_Deserialize,
  type BatchRenamePlan,
  type BatchRenameRequest_Deserialize,
  type BatchRenameRule_Deserialize,
  type BatchRenameRuleType,
  type FileEntry,
} from "../../lib/ipc";
import { Modal } from "./Modal";
import { RULE_TYPES, changeRuleType, createRule, defaultOptions, ruleTypeLabelKey } from "../../features/batch-rename/rules";

type Props = {
  entries: FileEntry[];
  onClose: () => void;
  onChanged: () => void;
};

/** 批量重命名弹窗：规则编辑、实时预览、逐项排除/手改名称、冲突处理与整批撤销。 */
export function BatchRenameDialog(props: Props) {
  const capturedAt = Date.now();
  const [rules, setRules] = createSignal<BatchRenameRule_Deserialize[]>([createRule("findReplace")]);
  const [options, setOptions] = createSignal<BatchRenameOptions_Deserialize>(defaultOptions());
  const [excluded, setExcluded] = createSignal<string[]>([]);
  const [manualNames, setManualNames] = createSignal<Record<string, string>>({});
  const [plan, setPlan] = createSignal<BatchRenamePlan>();
  const [previewError, setPreviewError] = createSignal<string>();
  const [actionError, setActionError] = createSignal<string>();
  const [busy, setBusy] = createSignal(false);

  const buildRequest = (): BatchRenameRequest_Deserialize => ({
    entries: props.entries as unknown as BatchRenameRequest_Deserialize["entries"],
    rules: rules(),
    options: options(),
    excludedPaths: excluded(),
    manualNames: manualNames(),
    capturedAt,
  });

  let previewSeq = 0;
  createEffect(() => {
    const request = buildRequest();
    const seq = ++previewSeq;
    const timer = setTimeout(() => {
      previewBatchRename(request)
        .then((next) => {
          if (seq !== previewSeq) return;
          setPlan(next);
          setPreviewError(undefined);
        })
        .catch((err) => {
          if (seq !== previewSeq) return;
          setPlan(undefined);
          setPreviewError(errorText(err));
        });
    }, 100);
    onCleanup(() => clearTimeout(timer));
  });

  function updateRule(index: number, patch: Partial<BatchRenameRule_Deserialize>) {
    setRules((list) => list.map((rule, i) => (i === index ? { ...rule, ...patch } : rule)));
  }

  function moveRule(index: number, delta: number) {
    setRules((list) => {
      const target = index + delta;
      if (target < 0 || target >= list.length) return list;
      const next = [...list];
      const [item] = next.splice(index, 1);
      if (item) next.splice(target, 0, item);
      return next;
    });
  }

  function toggleExcluded(target: string, isExcluded: boolean) {
    setExcluded((list) =>
      isExcluded ? (list.includes(target) ? list : [...list, target]) : list.filter((item) => item !== target),
    );
  }

  function setManualName(target: string, value: string) {
    setManualNames((current) => {
      const next = { ...current };
      if (value === "") delete next[target];
      else next[target] = value;
      return next;
    });
  }

  function numberValue(event: Event): number {
    const value = Number((event.currentTarget as HTMLInputElement).value);
    return Number.isFinite(value) ? Math.trunc(value) : 0;
  }

  async function execute() {
    setBusy(true);
    setActionError(undefined);
    try {
      const report = await executeBatchRename(buildRequest());
      props.onChanged();
      if (report.failures.length > 0) {
        setActionError(`${t("batchRename.failed", report.failures.length)}: ${report.failures[0]!.message}`);
        setPlan(await previewBatchRename(buildRequest()).catch(() => undefined));
      } else {
        props.onClose();
      }
    } catch (err) {
      setActionError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  async function undo() {
    setBusy(true);
    setActionError(undefined);
    try {
      const report = await undoBatchRename();
      props.onChanged();
      if (report.failures.length > 0) {
        setActionError(`${t("batchRename.failed", report.failures.length)}: ${report.failures[0]!.message}`);
      } else {
        props.onClose();
      }
    } catch (err) {
      setActionError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  const includedCount = () =>
    plan()?.items.filter((item) => item.isIncluded && item.isChanged && !item.hasError && !item.hasConflict).length ?? 0;

  return (
    <Modal
      open
      wide
      title={t("ui.runtime.145", props.entries.length)}
      onClose={props.onClose}
      footer={
        <>
          <button class="btn" disabled={busy()} onClick={() => void undo()}>
            {t("ui.482")}
          </button>
          <button class="btn" onClick={() => props.onClose()}>
            {t("dialog.cancel")}
          </button>
          <button
            class="btn btn-primary"
            disabled={busy() || !plan()?.canExecute}
            onClick={() => void execute()}
          >
            {t("batchRename.execute")}
          </button>
        </>
      }
    >
      <Show when={actionError()}>
        <p class="batch-rename-error">{actionError()}</p>
      </Show>

      <div class="batch-rename-section">
        <div class="batch-rename-section-head">
          <span>{t("batchRename.rules")}</span>
          <button class="btn task-btn" onClick={() => setRules((list) => [...list, createRule("findReplace")])}>
            {t("batchRename.addRule")}
          </button>
        </div>
        <Show when={rules().length === 0}>
          <p class="task-empty">{t("batchRename.noRules")}</p>
        </Show>
        <Index each={rules()}>
          {(rule, index) => (
            <div class="batch-rename-rule">
              <div class="batch-rename-rule-head">
                <select
                  class="modal-input"
                  value={rule().type}
                  onChange={(e) =>
                    updateRule(index, changeRuleType(rule(), e.currentTarget.value as BatchRenameRuleType))
                  }
                >
                  {RULE_TYPES.map((type) => (
                    <option value={type}>{t(ruleTypeLabelKey(type))}</option>
                  ))}
                </select>
                <select
                  class="modal-input"
                  title={t("batchRename.appliesTo")}
                  value={rule().appliesTo ?? "all"}
                  onChange={(e) =>
                    updateRule(index, {
                      appliesTo: e.currentTarget.value as NonNullable<BatchRenameRule_Deserialize["appliesTo"]>,
                    })
                  }
                >
                  <option value="all">{t("batchRename.apply.all")}</option>
                  <option value="files">{t("batchRename.apply.files")}</option>
                  <option value="folders">{t("batchRename.apply.folders")}</option>
                </select>
                <label class="modal-check batch-rename-enabled">
                  <input
                    type="checkbox"
                    checked={rule().isEnabled ?? true}
                    onChange={(e) => updateRule(index, { isEnabled: e.currentTarget.checked })}
                  />
                  {t("batchRename.enabled")}
                </label>
                <button
                  class="btn task-btn"
                  title={t("tasks.literal.020")}
                  aria-label={t("tasks.literal.020")}
                  disabled={index === 0}
                  onClick={() => moveRule(index, -1)}
                >
                  ↑
                </button>
                <button
                  class="btn task-btn"
                  title={t("tasks.literal.021")}
                  aria-label={t("tasks.literal.021")}
                  disabled={index === rules().length - 1}
                  onClick={() => moveRule(index, 1)}
                >
                  ↓
                </button>
                <button
                  class="btn task-btn"
                  title={t("batchRename.removeRule")}
                  aria-label={t("batchRename.removeRule")}
                  onClick={() => setRules((list) => list.filter((_, i) => i !== index))}
                >
                  ×
                </button>
              </div>

              <Switch>
                <Match when={rule().type === "findReplace"}>
                  <div class="batch-rename-fields">
                    <label class="modal-field">
                      {t("batchRename.field.find")}
                      <input
                        class="modal-input"
                        value={rule().findText ?? ""}
                        onInput={(e) => updateRule(index, { findText: e.currentTarget.value })}
                      />
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.replace")}
                      <input
                        class="modal-input"
                        value={rule().replaceText ?? ""}
                        onInput={(e) => updateRule(index, { replaceText: e.currentTarget.value })}
                      />
                    </label>
                    <label class="modal-check">
                      <input
                        type="checkbox"
                        checked={rule().useRegex ?? false}
                        onChange={(e) => updateRule(index, { useRegex: e.currentTarget.checked })}
                      />
                      {t("batchRename.field.useRegex")}
                    </label>
                    <label class="modal-check">
                      <input
                        type="checkbox"
                        checked={rule().caseSensitive ?? false}
                        onChange={(e) => updateRule(index, { caseSensitive: e.currentTarget.checked })}
                      />
                      {t("batchRename.field.caseSensitive")}
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.matchOccurrence")}
                      <input
                        class="modal-input"
                        type="number"
                        value={rule().matchOccurrence ?? 0}
                        onInput={(e) => updateRule(index, { matchOccurrence: numberValue(e) })}
                      />
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.target")}
                      <select
                        class="modal-input"
                        value={rule().target ?? "name"}
                        onChange={(e) =>
                          updateRule(index, {
                            target: e.currentTarget.value as NonNullable<BatchRenameRule_Deserialize["target"]>,
                          })
                        }
                      >
                        <option value="name">{t("batchRename.target.name")}</option>
                        <option value="extension">{t("batchRename.target.extension")}</option>
                        <option value="fullName">{t("batchRename.target.fullName")}</option>
                      </select>
                    </label>
                  </div>
                </Match>
                <Match when={rule().type === "addPrefix"}>
                  <div class="batch-rename-fields">
                    <label class="modal-field">
                      {t("batchRename.field.prefix")}
                      <input
                        class="modal-input"
                        value={rule().prefixText ?? ""}
                        onInput={(e) => updateRule(index, { prefixText: e.currentTarget.value })}
                      />
                    </label>
                  </div>
                </Match>
                <Match when={rule().type === "addSuffix"}>
                  <div class="batch-rename-fields">
                    <label class="modal-field">
                      {t("batchRename.field.suffix")}
                      <input
                        class="modal-input"
                        value={rule().suffixText ?? ""}
                        onInput={(e) => updateRule(index, { suffixText: e.currentTarget.value })}
                      />
                    </label>
                  </div>
                </Match>
                <Match when={rule().type === "sequence"}>
                  <div class="batch-rename-fields">
                    <label class="modal-field">
                      {t("batchRename.field.sequenceStart")}
                      <input
                        class="modal-input"
                        type="number"
                        value={rule().sequenceStart ?? 1}
                        onInput={(e) => updateRule(index, { sequenceStart: numberValue(e) })}
                      />
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.sequenceStep")}
                      <input
                        class="modal-input"
                        type="number"
                        value={rule().sequenceStep ?? 1}
                        onInput={(e) => updateRule(index, { sequenceStep: numberValue(e) })}
                      />
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.sequencePadding")}
                      <input
                        class="modal-input"
                        type="number"
                        value={rule().sequencePadding ?? 3}
                        onInput={(e) => updateRule(index, { sequencePadding: numberValue(e) })}
                      />
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.separator")}
                      <input
                        class="modal-input"
                        value={rule().separator ?? "_"}
                        onInput={(e) => updateRule(index, { separator: e.currentTarget.value })}
                      />
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.placement")}
                      <select
                        class="modal-input"
                        value={rule().placement ?? "after"}
                        onChange={(e) =>
                          updateRule(index, {
                            placement: e.currentTarget.value as NonNullable<BatchRenameRule_Deserialize["placement"]>,
                          })
                        }
                      >
                        <option value="before">{t("batchRename.placement.before")}</option>
                        <option value="after">{t("batchRename.placement.after")}</option>
                        <option value="atPosition">{t("batchRename.placement.atPosition")}</option>
                      </select>
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.position")}
                      <input
                        class="modal-input"
                        type="number"
                        value={rule().position ?? 0}
                        onInput={(e) => updateRule(index, { position: numberValue(e) })}
                      />
                    </label>
                  </div>
                </Match>
                <Match when={rule().type === "date"}>
                  <div class="batch-rename-fields">
                    <label class="modal-field">
                      {t("batchRename.field.dateFormat")}
                      <input
                        class="modal-input"
                        value={rule().dateFormat ?? "yyyy-MM-dd"}
                        onInput={(e) => updateRule(index, { dateFormat: e.currentTarget.value })}
                      />
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.dateSource")}
                      <select
                        class="modal-input"
                        value={rule().dateSource ?? "current"}
                        onChange={(e) =>
                          updateRule(index, {
                            dateSource: e.currentTarget.value as NonNullable<BatchRenameRule_Deserialize["dateSource"]>,
                          })
                        }
                      >
                        <option value="current">{t("batchRename.date.current")}</option>
                        <option value="created">{t("batchRename.date.created")}</option>
                        <option value="modified">{t("batchRename.date.modified")}</option>
                        <option value="photoTaken">{t("batchRename.date.photoTaken")}</option>
                      </select>
                    </label>
                    <label class="modal-check">
                      <input
                        type="checkbox"
                        checked={rule().fallbackToModified ?? false}
                        onChange={(e) => updateRule(index, { fallbackToModified: e.currentTarget.checked })}
                      />
                      {t("batchRename.field.fallbackToModified")}
                    </label>
                  </div>
                </Match>
                <Match when={rule().type === "caseConversion"}>
                  <div class="batch-rename-fields">
                    <label class="modal-field">
                      {t("batchRename.field.caseMode")}
                      <select
                        class="modal-input"
                        value={rule().caseMode ?? "uppercase"}
                        onChange={(e) =>
                          updateRule(index, {
                            caseMode: e.currentTarget.value as NonNullable<BatchRenameRule_Deserialize["caseMode"]>,
                          })
                        }
                      >
                        <option value="uppercase">{t("batchRename.case.uppercase")}</option>
                        <option value="lowercase">{t("batchRename.case.lowercase")}</option>
                        <option value="titleCase">{t("batchRename.case.titleCase")}</option>
                      </select>
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.target")}
                      <select
                        class="modal-input"
                        value={rule().target ?? "name"}
                        onChange={(e) =>
                          updateRule(index, {
                            target: e.currentTarget.value as NonNullable<BatchRenameRule_Deserialize["target"]>,
                          })
                        }
                      >
                        <option value="name">{t("batchRename.target.name")}</option>
                        <option value="extension">{t("batchRename.target.extension")}</option>
                        <option value="fullName">{t("batchRename.target.fullName")}</option>
                      </select>
                    </label>
                  </div>
                </Match>
                <Match when={rule().type === "insertText"}>
                  <div class="batch-rename-fields">
                    <label class="modal-field">
                      {t("batchRename.field.text")}
                      <input
                        class="modal-input"
                        value={rule().text ?? ""}
                        onInput={(e) => updateRule(index, { text: e.currentTarget.value })}
                      />
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.placement")}
                      <select
                        class="modal-input"
                        value={rule().placement ?? "after"}
                        onChange={(e) =>
                          updateRule(index, {
                            placement: e.currentTarget.value as NonNullable<BatchRenameRule_Deserialize["placement"]>,
                          })
                        }
                      >
                        <option value="before">{t("batchRename.placement.before")}</option>
                        <option value="after">{t("batchRename.placement.after")}</option>
                        <option value="atPosition">{t("batchRename.placement.atPosition")}</option>
                      </select>
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.position")}
                      <input
                        class="modal-input"
                        type="number"
                        value={rule().position ?? 0}
                        onInput={(e) => updateRule(index, { position: numberValue(e) })}
                      />
                    </label>
                  </div>
                </Match>
                <Match when={rule().type === "removeText"}>
                  <div class="batch-rename-fields">
                    <label class="modal-field">
                      {t("batchRename.field.position")}
                      <input
                        class="modal-input"
                        type="number"
                        value={rule().position ?? 0}
                        onInput={(e) => updateRule(index, { position: numberValue(e) })}
                      />
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.removeLength")}
                      <input
                        class="modal-input"
                        type="number"
                        value={rule().removeLength ?? 1}
                        onInput={(e) => updateRule(index, { removeLength: numberValue(e) })}
                      />
                    </label>
                  </div>
                </Match>
                <Match when={rule().type === "template"}>
                  <div class="batch-rename-fields">
                    <label class="modal-field">
                      {t("batchRename.field.templateText")}
                      <input
                        class="modal-input"
                        value={rule().templateText ?? "{name}_{n:000}"}
                        onInput={(e) => updateRule(index, { templateText: e.currentTarget.value })}
                      />
                    </label>
                  </div>
                </Match>
                <Match when={rule().type === "cleanup"}>
                  <div class="batch-rename-fields">
                    <label class="modal-check">
                      <input
                        type="checkbox"
                        checked={rule().trimWhitespace ?? true}
                        onChange={(e) => updateRule(index, { trimWhitespace: e.currentTarget.checked })}
                      />
                      {t("batchRename.field.trimWhitespace")}
                    </label>
                    <label class="modal-check">
                      <input
                        type="checkbox"
                        checked={rule().collapseWhitespace ?? true}
                        onChange={(e) => updateRule(index, { collapseWhitespace: e.currentTarget.checked })}
                      />
                      {t("batchRename.field.collapseWhitespace")}
                    </label>
                    <label class="modal-check">
                      <input
                        type="checkbox"
                        checked={rule().normalizeSeparators ?? false}
                        onChange={(e) => updateRule(index, { normalizeSeparators: e.currentTarget.checked })}
                      />
                      {t("batchRename.field.normalizeSeparators")}
                    </label>
                    <label class="modal-field">
                      {t("batchRename.field.separator")}
                      <input
                        class="modal-input"
                        value={rule().separator ?? "_"}
                        onInput={(e) => updateRule(index, { separator: e.currentTarget.value })}
                      />
                    </label>
                  </div>
                </Match>
                <Match when={rule().type === "extension"}>
                  <div class="batch-rename-fields">
                    <label class="modal-field">
                      {t("batchRename.field.extensionText")}
                      <input
                        class="modal-input"
                        value={rule().extensionText ?? ""}
                        onInput={(e) => updateRule(index, { extensionText: e.currentTarget.value })}
                      />
                    </label>
                  </div>
                </Match>
              </Switch>
            </div>
          )}
        </Index>
      </div>

      <div class="batch-rename-section batch-rename-options">
        <label class="modal-check">
          <input
            type="checkbox"
            checked={options().resolveConflicts ?? false}
            onChange={(e) => setOptions((prev) => ({ ...prev, resolveConflicts: e.currentTarget.checked }))}
          />
          {t("batchRename.resolveConflicts")}
        </label>
        <span class="batch-rename-hint">{t("batchRename.manualHint")}</span>
      </div>

      <div class="batch-rename-section">
        <div class="batch-rename-section-head">
          <span>{t("batchRename.preview")}</span>
          <span class="batch-rename-count">{t("tasks.item-count", includedCount(), props.entries.length)}</span>
        </div>
        <Show when={previewError()}>
          <p class="batch-rename-error">{t("batchRename.previewFailed", previewError())}</p>
        </Show>
        <Show when={plan() && plan()!.items.length === 0}>
          <p class="task-empty">{t("batchRename.noChanges")}</p>
        </Show>
        <div class="batch-rename-list">
          <Index each={plan()?.items ?? []}>
            {(item) => (
              <div
                class="batch-rename-row"
                classList={{
                  excluded: !item().isIncluded,
                  invalid: item().hasError || item().hasConflict,
                }}
              >
                <input
                  type="checkbox"
                  title={t("ui.471")}
                  aria-label={t("ui.471")}
                  checked={item().isIncluded}
                  onChange={(e) => toggleExcluded(item().originalPath, !e.currentTarget.checked)}
                />
                <span class="batch-rename-original" title={item().originalPath}>
                  {item().originalName}
                </span>
                <span class="batch-rename-arrow">→</span>
                <input
                  class="modal-input batch-rename-name"
                  value={manualNames()[item().originalPath] ?? item().newName}
                  onInput={(e) => setManualName(item().originalPath, e.currentTarget.value)}
                />
                <Show when={item().hasConflict}>
                  <span class="batch-rename-issue" title={item().errorReason}>
                    {t("batchRename.conflict")}
                  </span>
                </Show>
                <Show when={item().hasError}>
                  <span class="batch-rename-issue" title={item().errorReason}>
                    {t("batchRename.error")}
                  </span>
                </Show>
                <Show when={!item().isIncluded}>
                  <span class="batch-rename-excluded">{t("batchRename.excluded")}</span>
                </Show>
              </div>
            )}
          </Index>
        </div>
      </div>
    </Modal>
  );
}
