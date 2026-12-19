import { For, Show, createSignal, onCleanup, onMount, type JSX } from "solid-js";
import { t } from "../../i18n";
import { PANE_LAYOUTS, paneLayoutDef, type PaneLayout } from "./layout";

export { PANE_LAYOUTS, paneLayoutDef, type PaneLayout } from "./layout";

/** 按布局定义把槽位换算成图标里的矩形。 */
function iconRects(layout: PaneLayout, width: number, height: number) {
  const def = paneLayoutDef(layout);
  const area = { x: 1, y: 1, w: width - 2, h: height - 2 };
  const gap = Math.min(2, Math.min(area.w / def.columns, area.h / def.rows) / 3);
  const totalCols = def.columnWeights?.reduce((a, b) => a + b, 0) ?? def.columns;
  const totalRows = def.rowWeights?.reduce((a, b) => a + b, 0) ?? def.rows;
  const unitW = (area.w - gap * (def.columns - 1)) / totalCols;
  const unitH = (area.h - gap * (def.rows - 1)) / totalRows;
  const prefix = (weights: number[] | undefined, index: number) =>
    weights ? weights.slice(0, index).reduce((a, b) => a + b, 0) : index;
  const span = (weights: number[] | undefined, index: number, count: number) =>
    weights ? weights.slice(index, index + count).reduce((a, b) => a + b, 0) : count;
  return def.slots.map((s) => {
    const colWeight = span(def.columnWeights, s.col, s.colSpan);
    const rowWeight = span(def.rowWeights, s.row, s.rowSpan);
    return {
      x: area.x + prefix(def.columnWeights, s.col) * unitW + s.col * gap,
      y: area.y + prefix(def.rowWeights, s.row) * unitH + s.row * gap,
      w: colWeight * unitW + (s.colSpan - 1) * gap,
      h: rowWeight * unitH + (s.rowSpan - 1) * gap,
    };
  });
}

export function PaneLayoutIcon(props: { layout: PaneLayout }) {
  return (
    <svg class="pane-layout-icon" viewBox="0 0 52 34" width="52" height="34" aria-hidden="true">
      <For each={iconRects(props.layout, 52, 34)}>
        {(rect) => <rect x={rect.x} y={rect.y} width={rect.w} height={rect.h} rx="1.5" />}
      </For>
    </svg>
  );
}

/** 标题栏上的窗格布局按钮：点击弹出 12 种布局的网格面板。 */
export function PaneLayoutButton(props: { layout: PaneLayout; onSelect: (layout: PaneLayout) => void }) {
  const [open, setOpen] = createSignal(false);
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") setOpen(false);
  };
  onMount(() => window.addEventListener("keydown", onKey));
  onCleanup(() => window.removeEventListener("keydown", onKey));

  return (
    <>
      <button
        class="titlebar-btn"
        classList={{ active: open() }}
        title={t("ui.071")}
        aria-label={t("ui.071")}
        onClick={() => setOpen((v) => !v)}
      >
        <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden="true">
          <rect x="3" y="4" width="18" height="16" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.6" />
          <path d="M12 4v16" stroke="currentColor" stroke-width="1.6" />
        </svg>
      </button>
      <Show when={open()}>
        <div class="pane-layout-backdrop" onMouseDown={() => setOpen(false)} />
        <div class="pane-layout-popup" role="dialog" aria-label={t("ui.071")}>
          <div class="pane-layout-title">{t("ui.071")}</div>
          <div class="pane-layout-grid">
            <For each={PANE_LAYOUTS}>
              {(item) => (
                <button
                  class="layout-choice"
                  classList={{ selected: props.layout === item.key }}
                  title={t(item.labelKey)}
                  onClick={() => {
                    props.onSelect(item.key);
                    setOpen(false);
                  }}
                >
                  <PaneLayoutIcon layout={item.key} />
                  <span class="layout-choice-label">{t(item.labelKey)}</span>
                </button>
              )}
            </For>
          </div>
        </div>
      </Show>
    </>
  );
}

/** 按布局把窗格排进 CSS 网格；renderPane 收到槽位序号，0 是主窗格。 */
export function PaneLayoutGrid(props: {
  layout: PaneLayout;
  activeIndex?: number;
  renderPane: (index: number) => JSX.Element;
}) {
  const def = () => paneLayoutDef(props.layout);
  const columns = () => {
    const weights = def().columnWeights;
    return weights ? weights.map((w) => `${w}fr`).join(" ") : `repeat(${def().columns}, 1fr)`;
  };
  const rows = () => {
    const weights = def().rowWeights;
    return weights ? weights.map((w) => `${w}fr`).join(" ") : `repeat(${def().rows}, 1fr)`;
  };
  return (
    <div class="pane-layout" classList={{ multi: def().slots.length > 1 }} style={{ "grid-template-columns": columns(), "grid-template-rows": rows() }}>
      <For each={def().slots}>
        {(s, index) => (
          <div
            class="pane-slot"
            classList={{ active: props.activeIndex === index() }}
            style={{ "grid-row": `${s.row + 1} / span ${s.rowSpan}`, "grid-column": `${s.col + 1} / span ${s.colSpan}` }}
          >
            {props.renderPane(index())}
          </div>
        )}
      </For>
    </div>
  );
}
