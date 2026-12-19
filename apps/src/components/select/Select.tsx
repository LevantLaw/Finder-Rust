import { createEffect, createMemo, createSignal, For, onCleanup, Show } from "solid-js";
import { Icon } from "../icon/Icon";

export type SelectOption = {
  value: string;
  label: string;
  /** 应用图标（data URL 或图片地址），可省略。 */
  icon?: string;
  disabled?: boolean;
};

export type SelectSize = "default" | "compact" | "small" | "large";

type Props = {
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
  size?: SelectSize;
  class?: string;
  disabled?: boolean;
  ariaLabel?: string;
  placeholder?: string;
};

/**
 * 自定义下拉框：使用统一的高度档位与右键菜单表面。
 * 对外保持原生 `<select>` 的字符串 value / onChange 语义。
 */
export function Select(props: Props) {
  const [open, setOpen] = createSignal(false);
  const [activeIndex, setActiveIndex] = createSignal(-1);
  let wrapper: HTMLDivElement | undefined;

  const selectedIndex = createMemo(() =>
    props.options.findIndex((option) => option.value === props.value),
  );
  const selected = createMemo(() => props.options[selectedIndex()]);

  const openMenu = () => {
    if (props.disabled) return;
    const index = selectedIndex();
    const fallback = props.options.findIndex((option) => !option.disabled);
    setActiveIndex(index >= 0 ? index : fallback);
    setOpen(true);
  };

  const closeMenu = () => {
    setOpen(false);
    setActiveIndex(-1);
  };

  const choose = (option: SelectOption) => {
    if (option.disabled) return;
    closeMenu();
    if (option.value !== props.value) props.onChange(option.value);
  };

  const move = (delta: number) => {
    const list = props.options;
    if (list.length === 0) return;
    let index = activeIndex();
    if (index < 0) index = delta > 0 ? -1 : list.length;
    for (let step = 0; step < list.length; step++) {
      index = (index + delta + list.length) % list.length;
      if (!list[index]?.disabled) {
        setActiveIndex(index);
        return;
      }
    }
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (props.disabled) return;
    if (event.key === "Escape") {
      if (open()) {
        event.preventDefault();
        event.stopPropagation();
        closeMenu();
      }
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!open()) {
        openMenu();
        return;
      }
      move(event.key === "ArrowDown" ? 1 : -1);
      return;
    }
    if (event.key === "Home" || event.key === "End") {
      if (!open()) return;
      event.preventDefault();
      const order = props.options.map((_, index) => index);
      if (event.key === "End") order.reverse();
      const found = order.find((index) => !props.options[index]?.disabled);
      if (found != null) setActiveIndex(found);
      return;
    }
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      if (!open()) {
        openMenu();
        return;
      }
      const option = props.options[activeIndex()];
      if (option) choose(option);
    }
  };

  createEffect(() => {
    if (!open()) return;
    const onPointerDown = (event: MouseEvent) => {
      if (wrapper && !wrapper.contains(event.target as Node)) closeMenu();
    };
    document.addEventListener("mousedown", onPointerDown, true);
    onCleanup(() => document.removeEventListener("mousedown", onPointerDown, true));
  });

  createEffect(() => {
    if (props.disabled) closeMenu();
  });

  const sizeClass = () =>
    props.size && props.size !== "default" ? ` ${props.size}` : "";

  return (
    <div
      ref={wrapper}
      class={`select${sizeClass()}${props.class ? ` ${props.class}` : ""}`}
      classList={{ open: open(), disabled: props.disabled }}
    >
      <button
        type="button"
        class="select-trigger"
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded={open()}
        aria-label={props.ariaLabel}
        disabled={props.disabled}
        onClick={() => (open() ? closeMenu() : openMenu())}
        onKeyDown={onKeyDown}
      >
        <Show when={selected()?.icon}>
          {(icon) => <img class="select-icon" src={icon()} alt="" />}
        </Show>
        <span class="select-value" classList={{ placeholder: !selected() }}>
          {selected()?.label ?? props.placeholder ?? ""}
        </span>
        <span class="select-chevron">
          <Icon descriptor={{ variant: "glyph", name: "chevron-down" }} size={12} />
        </span>
      </button>
      <Show when={open()}>
        <ul class="select-menu" role="listbox" aria-label={props.ariaLabel}>
          <For each={props.options}>
            {(option, index) => (
              <li
                class="select-option"
                classList={{
                  selected: option.value === props.value,
                  active: index() === activeIndex(),
                  disabled: option.disabled,
                }}
                role="option"
                aria-selected={option.value === props.value ? "true" : "false"}
                aria-disabled={option.disabled ? "true" : undefined}
                onMouseEnter={() => {
                  if (!option.disabled) setActiveIndex(index());
                }}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => choose(option)}
              >
                <span class="select-option-icon">
                  <Show when={option.icon}>
                    {(icon) => <img src={icon()} alt="" />}
                  </Show>
                </span>
                <span class="select-option-label">{option.label}</span>
                <Show when={option.value === props.value}>
                  <span class="select-option-check">
                    <Icon descriptor={{ variant: "glyph", name: "check" }} size={12} />
                  </span>
                </Show>
              </li>
            )}
          </For>
        </ul>
      </Show>
    </div>
  );
}
