import { test } from "node:test";
import assert from "node:assert/strict";
import {
  bindingFromKeyEvent,
  formatBindingDisplay,
  isTextInputTarget,
  matchesAnyShortcut,
  matchesShortcut,
  normalizeEventKey,
  parseBinding,
} from "../../src/lib/shortcuts.ts";

const event = (key: string, mods: Partial<Record<"metaKey" | "ctrlKey" | "altKey" | "shiftKey", boolean>> = {}) => ({
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  key,
  ...mods,
});

test("parseBinding 与 normalizeEventKey 规范化组合键", () => {
  assert.deepEqual(parseBinding("cmd+shift+="), { cmd: true, ctrl: false, alt: false, shift: true, key: "=" });
  assert.equal(normalizeEventKey(" "), "space");
  assert.equal(normalizeEventKey("Backspace"), "backspace");
  assert.equal(normalizeEventKey("Delete"), "delete");
  assert.equal(normalizeEventKey("Enter"), "enter");
  assert.equal(normalizeEventKey("ArrowUp"), "arrowup");
  assert.equal(normalizeEventKey("+"), "=");
  assert.equal(normalizeEventKey(">"), ".");
});

test("固定键：Backspace / Delete / Enter / Space 只在无修饰键时匹配", () => {
  assert.equal(matchesShortcut(event("Backspace"), "backspace"), true);
  assert.equal(matchesShortcut(event("Backspace", { metaKey: true }), "backspace"), false);
  assert.equal(matchesShortcut(event("Delete"), "delete"), true);
  assert.equal(matchesShortcut(event("Enter"), "enter"), true);
  assert.equal(matchesShortcut(event(" "), "space"), true);
});

test("导航与缩放组合键匹配", () => {
  assert.equal(matchesShortcut(event("ArrowUp", { metaKey: true }), "cmd+arrowup"), true);
  assert.equal(matchesShortcut(event("ArrowDown", { metaKey: true }), "cmd+arrowdown"), true);
  assert.equal(matchesShortcut(event("[", { metaKey: true }), "cmd+["), true);
  assert.equal(matchesShortcut(event("=", { metaKey: true }), "cmd+="), true);
  assert.equal(matchesShortcut(event("+", { metaKey: true, shiftKey: true }), "cmd+shift+="), true);
  assert.equal(matchesShortcut(event("-", { metaKey: true }), "cmd+-"), true);
  assert.equal(matchesShortcut(event("=", { metaKey: true, shiftKey: true }), "cmd+="), false);
});

test("别名命中主绑定之外的组合", () => {
  assert.equal(matchesAnyShortcut(event("ArrowRight", { metaKey: true }), "cmd+]", ["ctrl+]", "cmd+arrowright"]), true);
  assert.equal(matchesAnyShortcut(event("f", { metaKey: true, shiftKey: true }), "cmd+k", ["cmd+shift+f"]), true);
  assert.equal(matchesAnyShortcut(event("=", { metaKey: true, shiftKey: true }), "cmd+=", ["cmd+shift+="]), true);
  assert.equal(matchesAnyShortcut(event("c", { ctrlKey: true }), "cmd+c", ["ctrl+c"]), true);
  assert.equal(matchesAnyShortcut(event("c", { metaKey: true }), "cmd+c", ["ctrl+c"]), true);
  assert.equal(matchesAnyShortcut(event("j", { metaKey: true }), "cmd+c", ["ctrl+c"]), false);
});

test("输入框、文本域、下拉框与可编辑区域不触发快捷键", () => {
  assert.equal(isTextInputTarget({ tagName: "INPUT" }), true);
  assert.equal(isTextInputTarget({ tagName: "textarea" }), true);
  assert.equal(isTextInputTarget({ tagName: "SELECT" }), true);
  assert.equal(isTextInputTarget({ tagName: "DIV", isContentEditable: true }), true);
  assert.equal(isTextInputTarget({ tagName: "DIV", isContentEditable: false }), false);
  assert.equal(isTextInputTarget(null), false);
});

test("快捷键展示格式使用符号与加号分隔", () => {
  assert.equal(formatBindingDisplay("cmd+ctrl+k"), "⌘+⌃+K");
  assert.equal(formatBindingDisplay("cmd+shift+alt+arrowup"), "⌘+⌥+⇧+↑");
  assert.equal(formatBindingDisplay("cmd+="), "⌘+=");
  assert.equal(formatBindingDisplay("cmd+["), "⌘+[");
  assert.equal(formatBindingDisplay("space"), "Space");
  assert.equal(formatBindingDisplay("backspace"), "⌫");
});

test("录制键盘事件生成绑定串并忽略纯修饰键", () => {
  assert.equal(bindingFromKeyEvent(event("k", { metaKey: true, ctrlKey: true })), "cmd+ctrl+k");
  assert.equal(bindingFromKeyEvent(event("K", { metaKey: true, shiftKey: true })), "cmd+shift+k");
  assert.equal(bindingFromKeyEvent(event("ArrowUp", { metaKey: true })), "cmd+arrowup");
  assert.equal(bindingFromKeyEvent(event("Meta", { metaKey: true })), null);
  assert.equal(bindingFromKeyEvent(event("Shift", { shiftKey: true })), null);
  assert.equal(bindingFromKeyEvent(event("Control", { ctrlKey: true })), null);
  assert.equal(bindingFromKeyEvent(event("Alt", { altKey: true })), null);
});

test("Cmd+Shift+. 切换隐藏文件（含大于号事件键）", () => {
  assert.equal(matchesShortcut(event(".", { metaKey: true, shiftKey: true }), "cmd+shift+."), true);
  assert.equal(matchesShortcut(event(">", { metaKey: true, shiftKey: true }), "cmd+shift+."), true);
  assert.equal(matchesShortcut(event("。", { metaKey: true, shiftKey: true }), "cmd+shift+."), true);
  assert.equal(matchesShortcut({ ...event("x", { metaKey: true, shiftKey: true }), code: "Period" }, "cmd+shift+."), true);
  assert.equal(matchesShortcut(event(".", { metaKey: true }), "cmd+shift+."), false);
  assert.equal(formatBindingDisplay("cmd+shift+."), "⌘+⇧+.");
  assert.equal(bindingFromKeyEvent(event(".", { metaKey: true, shiftKey: true })), "cmd+shift+.");
  assert.equal(bindingFromKeyEvent({ ...event(">", { metaKey: true, shiftKey: true }), code: "Period" }), "cmd+shift+.");
});
