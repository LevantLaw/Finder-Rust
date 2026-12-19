import { test } from "node:test";
import assert from "node:assert/strict";
import {
  RULE_TYPES,
  changeRuleType,
  createRule,
  defaultOptions,
  ruleTypeLabelKey,
} from "../../src/features/batch-rename/rules.ts";

test("rules: 新建规则带完整默认值和启用状态", () => {
  const rule = createRule("findReplace");
  assert.equal(rule.type, "findReplace");
  assert.equal(rule.isEnabled, true);
  assert.equal(rule.sequenceStart, 1);
  assert.equal(rule.sequenceStep, 1);
  assert.equal(rule.sequencePadding, 3);
  assert.equal(rule.separator, "_");
  assert.equal(rule.target, "name");
  assert.equal(rule.appliesTo, "all");
  assert.equal(rule.dateSource, "current");
});

test("rules: 切换类型重置类型字段但保留启用状态和适用范围", () => {
  const original = {
    ...createRule("findReplace"),
    isEnabled: false,
    appliesTo: "files" as const,
    findText: "abc",
  };
  const changed = changeRuleType(original, "sequence");
  assert.equal(changed.type, "sequence");
  assert.equal(changed.isEnabled, false);
  assert.equal(changed.appliesTo, "files");
  assert.equal(changed.findText, "");
  assert.equal(changed.sequencePadding, 3);
});

test("rules: 类型列表和标签 key 覆盖全部规则", () => {
  assert.equal(RULE_TYPES.length, 11);
  assert.ok(RULE_TYPES.includes("cleanup"));
  assert.equal(ruleTypeLabelKey("addPrefix"), "batchRename.type.addPrefix");
  const options = defaultOptions();
  assert.equal(options.sort, "input");
  assert.equal(options.resolveConflicts, false);
});
