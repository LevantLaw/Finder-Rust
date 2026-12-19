/** 快捷键解析与匹配：供 App 的 keydown 处理与测试共用，不依赖 DOM。 */

export type ShortcutEvent = {
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  key: string;
  code?: string;
};

export type ShortcutBindingParts = { cmd: boolean; ctrl: boolean; alt: boolean; shift: boolean; key: string };

export function parseBinding(binding: string): ShortcutBindingParts {
  const parts = binding.toLowerCase().split("+");
  const key = parts.pop() ?? "";
  const mods = new Set(parts);
  return { cmd: mods.has("cmd"), ctrl: mods.has("ctrl"), alt: mods.has("alt"), shift: mods.has("shift"), key };
}

export function normalizeEventKey(key: string, code?: string): string {
  // 布局差异下 Shift+句号的 key 可能是 ">"、"。" 等，用物理键位兜底。
  if (code === "Period") return ".";
  switch (key) {
    case " ":
      return "space";
    case "ArrowUp":
      return "arrowup";
    case "ArrowDown":
      return "arrowdown";
    case "ArrowLeft":
      return "arrowleft";
    case "ArrowRight":
      return "arrowright";
    case "Backspace":
      return "backspace";
    case "Delete":
      return "delete";
    case "Enter":
      return "enter";
    case "Tab":
      return "tab";
    case "Escape":
      return "escape";
    case ">":
    case "。":
      return ".";
    default:
      return key === "+" ? "=" : key.toLowerCase();
  }
}

/** 按设置库里保存的绑定串匹配键盘事件（修饰键需完全一致）。 */
export function matchesShortcut(e: ShortcutEvent, binding: string | undefined): boolean {
  if (!binding) return false;
  const parsed = parseBinding(binding);
  if (
    e.metaKey !== parsed.cmd ||
    e.ctrlKey !== parsed.ctrl ||
    e.altKey !== parsed.alt ||
    e.shiftKey !== parsed.shift
  ) {
    return false;
  }
  return normalizeEventKey(e.key, e.code) === parsed.key;
}

/** 主绑定或任一别名命中即算匹配。 */
export function matchesAnyShortcut(
  e: ShortcutEvent,
  binding: string | undefined,
  aliases: string[] | undefined,
): boolean {
  if (matchesShortcut(e, binding)) return true;
  return Boolean(aliases?.some((alias) => matchesShortcut(e, alias)));
}

const MODIFIER_LABELS: Record<string, string> = {
  cmd: "⌘",
  ctrl: "⌃",
  alt: "⌥",
  shift: "⇧",
};

const KEY_LABELS: Record<string, string> = {
  arrowup: "↑",
  arrowdown: "↓",
  arrowleft: "←",
  arrowright: "→",
  space: "Space",
  enter: "Enter",
  backspace: "⌫",
  delete: "⌦",
  tab: "Tab",
  escape: "Esc",
};

/** 把绑定串转成设置页展示格式，例如 cmd+ctrl+k → ⌘+⌃+K。 */
export function formatBindingDisplay(binding: string): string {
  if (!binding) return "";
  const parts = binding.toLowerCase().split("+");
  const key = parts.pop() ?? "";
  const modifiers = ["cmd", "ctrl", "alt", "shift"]
    .filter((modifier) => parts.includes(modifier))
    .map((modifier) => MODIFIER_LABELS[modifier]);
  const keyLabel = KEY_LABELS[key] ?? (key.length === 1 ? key.toUpperCase() : key);
  return [...modifiers, keyLabel].filter(Boolean).join("+");
}

const MODIFIER_KEYS = new Set(["Meta", "Control", "Alt", "Shift", "OS", "AltGraph"]);

/** 把快捷键录制时的键盘事件转成绑定串；只按下修饰键时返回 null。 */
export function bindingFromKeyEvent(event: ShortcutEvent): string | null {
  if (!event.key || MODIFIER_KEYS.has(event.key) || event.key === "Dead" || event.key === "Unidentified") {
    return null;
  }
  const key = normalizeEventKey(event.key, event.code);
  if (!key) return null;
  const modifiers: string[] = [];
  if (event.metaKey) modifiers.push("cmd");
  if (event.ctrlKey) modifiers.push("ctrl");
  if (event.altKey) modifiers.push("alt");
  if (event.shiftKey) modifiers.push("shift");
  return [...modifiers, key].join("+");
}

export type TextInputTarget = { tagName?: string; isContentEditable?: boolean } | null | undefined;

/** 输入框、文本域、下拉框或可编辑区域聚焦时不触发文件快捷键。 */
export function isTextInputTarget(target: TextInputTarget): boolean {
  if (!target) return false;
  const tag = target.tagName?.toUpperCase();
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable === true;
}
