import { For, onCleanup, onMount, Show } from "solid-js";
import { Icon } from "../icon/Icon";
import type { IconDescriptor } from "../../lib/ipc";

export type ContextMenuItem = {
  label?: string;
  onSelect?: () => void;
  danger?: boolean;
  separator?: boolean;
  icon?: IconDescriptor;
  /** 应用图标（data URL 或图片地址），优先于 glyph 图标。 */
  iconImage?: string;
  shortcut?: string;
  disabled?: boolean;
  checked?: boolean;
  submenu?: ContextMenuItem[];
  /** 条目菜单顶部横向快捷按钮（重命名/拷贝/剪切/删除）。 */
  quickAction?: boolean;
};

function MenuIcon(props: { item: ContextMenuItem; size?: number }) {
  return (
    <Show
      when={props.item.iconImage}
      fallback={
        <Show when={props.item.icon}>
          <Icon descriptor={props.item.icon!} size={props.size ?? 14} />
        </Show>
      }
    >
      {(src) => <img class="context-menu-image" src={src()} alt="" />}
    </Show>
  );
}

function cleanItems(items: ContextMenuItem[]): ContextMenuItem[] {
  const result: ContextMenuItem[] = [];
  for (const item of items) {
    if (item.separator && (result.length === 0 || result[result.length - 1]?.separator)) continue;
    result.push(item);
  }
  if (result.length > 0 && result[result.length - 1]?.separator) result.pop();
  return result;
}

function MenuList(props: { items: ContextMenuItem[]; onClose: () => void; sub?: boolean }) {
  const quick = () => (props.sub ? [] : props.items.filter((item) => item.quickAction && !item.separator));
  const standard = () => cleanItems(props.sub ? props.items : props.items.filter((item) => !item.quickAction));
  return (
    <ul class="context-menu" classList={{ "context-submenu": props.sub }} role="menu">
      <Show when={quick().length > 0}>
        <li class="context-quick-row">
          <div class="context-quick-bar">
            <For each={quick()}>
              {(item) => (
                <button
                  class="context-quick-action"
                  classList={{ disabled: item.disabled }}
                  role="menuitem"
                  aria-disabled={item.disabled ? "true" : undefined}
                  disabled={item.disabled}
                  title={item.shortcut ? `${item.label ?? ""} ${item.shortcut}` : item.label}
                  onClick={() => {
                    if (item.disabled) return;
                    props.onClose();
                    item.onSelect?.();
                  }}
                >
                  <span class="context-quick-icon">
                    <MenuIcon item={item} size={14} />
                  </span>
                  <span class="context-quick-label">{item.label}</span>
                </button>
              )}
            </For>
          </div>
        </li>
        <li class="context-menu-sep" role="separator">
          <hr />
        </li>
      </Show>
      <For each={standard()}>
        {(item) => (
          <Show
            when={!item.separator}
            fallback={
              <li class="context-menu-sep" role="separator">
                <hr />
              </li>
            }
          >
            <li class="context-menu-row">
              <button
                class="context-menu-item"
                classList={{ danger: item.danger, disabled: item.disabled }}
                role="menuitem"
                aria-disabled={item.disabled ? "true" : undefined}
                disabled={item.disabled}
                onClick={() => {
                  if (item.disabled || item.submenu) return;
                  props.onClose();
                  item.onSelect?.();
                }}
              >
                <span class="context-menu-icon">
                  <Show when={item.checked}>
                    <Icon descriptor={{ variant: "glyph", name: "check" }} size={12} />
                  </Show>
                  <Show when={!item.checked && item.icon}>
                    <MenuIcon item={item} size={14} />
                  </Show>
                </span>
                <span class="context-menu-label">{item.label}</span>
                <Show when={item.shortcut}>
                  <span class="context-menu-shortcut">{item.shortcut}</span>
                </Show>
                <Show when={item.submenu}>
                  <span class="context-menu-arrow">
                    <Icon descriptor={{ variant: "glyph", name: "chevron-right" }} size={10} />
                  </span>
                </Show>
              </button>
              <Show when={item.submenu}>
                <div class="context-submenu-wrap">
                  <MenuList items={item.submenu!} onClose={props.onClose} sub />
                </div>
              </Show>
            </li>
          </Show>
        )}
      </For>
    </ul>
  );
}

export function ContextMenu(props: { x: number; y: number; items: ContextMenuItem[]; onClose: () => void }) {
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") props.onClose();
  };
  onMount(() => window.addEventListener("keydown", onKey));
  onCleanup(() => window.removeEventListener("keydown", onKey));
  // 简单避免菜单贴边溢出：按视口估算并收回到屏幕内。
  const left = () => Math.min(props.x, Math.max(8, window.innerWidth - 230));
  const top = () => Math.min(props.y, Math.max(8, window.innerHeight - 40 * props.items.length));
  return (
    <>
      <div
        class="context-menu-backdrop"
        onMouseDown={() => props.onClose()}
        onContextMenu={(e) => {
          e.preventDefault();
          props.onClose();
        }}
      />
      <div class="context-menu-anchor" style={{ left: `${left()}px`, top: `${top()}px` }}>
        <MenuList items={props.items} onClose={props.onClose} />
      </div>
    </>
  );
}
