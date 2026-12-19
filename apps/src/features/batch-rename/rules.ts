import type {
  BatchRenameOptions_Deserialize,
  BatchRenameRule_Deserialize,
  BatchRenameRuleType,
} from "../../lib/ipc";

export const RULE_TYPES: BatchRenameRuleType[] = [
  "findReplace",
  "addPrefix",
  "addSuffix",
  "sequence",
  "date",
  "caseConversion",
  "insertText",
  "removeText",
  "template",
  "cleanup",
  "extension",
];

export function defaultOptions(): BatchRenameOptions_Deserialize {
  return {
    sort: "input",
    descending: false,
    restartPerDirectory: false,
    resolveConflicts: false,
    photoSortFallbackToModified: false,
  };
}

/** 新建一条启用中的规则，并填入后端会使用的默认值。 */
export function createRule(type: BatchRenameRuleType = "findReplace"): BatchRenameRule_Deserialize {
  return {
    type,
    isEnabled: true,
    findText: "",
    replaceText: "",
    prefixText: "",
    suffixText: "",
    sequenceStart: 1,
    sequenceStep: 1,
    sequencePadding: 3,
    separator: "_",
    dateFormat: "yyyy-MM-dd",
    caseMode: "uppercase",
    applyToExtension: false,
    target: "name",
    useRegex: false,
    caseSensitive: false,
    matchOccurrence: 0,
    placement: "after",
    position: 0,
    removeLength: 1,
    text: "",
    templateText: "{name}_{n:000}",
    dateSource: "current",
    fallbackToModified: false,
    trimWhitespace: true,
    collapseWhitespace: true,
    normalizeSeparators: false,
    extensionText: "",
    appliesTo: "all",
    fileExtensions: "",
  };
}

/** 切换规则类型时重置该类型的字段，只保留启用状态和适用范围。 */
export function changeRuleType(
  rule: BatchRenameRule_Deserialize,
  type: BatchRenameRuleType,
): BatchRenameRule_Deserialize {
  return {
    ...createRule(type),
    isEnabled: rule.isEnabled ?? true,
    appliesTo: rule.appliesTo ?? "all",
    fileExtensions: rule.fileExtensions ?? "",
  };
}

export function ruleTypeLabelKey(type: BatchRenameRuleType): string {
  return `batchRename.type.${type}`;
}
