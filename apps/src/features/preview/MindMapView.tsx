import { createSignal, For, Show } from "solid-js";
import { Icon } from "../../components/icon/Icon";
import { t } from "../../i18n";
import type { MindNode, Mindmap } from "../../lib/ipc";

type Props = { map: Mindmap };

/** 交互式思维导图：节点折叠/展开、缩放与拖拽平移。 */
export function MindMapView(props: Props) {
  const [collapsed, setCollapsed] = createSignal<Set<string>>(new Set());
  const [zoom, setZoom] = createSignal(1);
  const [offset, setOffset] = createSignal({ x: 0, y: 0 });
  let drag: { pointerId: number; startX: number; startY: number; originX: number; originY: number } | undefined;

  const toggle = (key: string) =>
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });

  const zoomBy = (delta: number) =>
    setZoom((value) => Math.min(2.5, Math.max(0.4, Math.round((value + delta) * 100) / 100)));

  const fit = () => {
    setZoom(1);
    setOffset({ x: 0, y: 0 });
  };

  const onPointerDown = (event: PointerEvent) => {
    if ((event.target as HTMLElement).closest("button")) return;
    drag = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      originX: offset().x,
      originY: offset().y,
    };
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  };

  const onPointerMove = (event: PointerEvent) => {
    if (!drag || drag.pointerId !== event.pointerId) return;
    setOffset({
      x: drag.originX + event.clientX - drag.startX,
      y: drag.originY + event.clientY - drag.startY,
    });
  };

  const onPointerUp = (event: PointerEvent) => {
    if (!drag || drag.pointerId !== event.pointerId) return;
    drag = undefined;
    (event.currentTarget as HTMLElement).releasePointerCapture(event.pointerId);
  };

  return (
    <div class="mindmap">
      <div class="mindmap-toolbar">
        <span class="mindmap-title">{props.map.title || t("preview.mind-map.untitled")}</span>
        <span class="mindmap-actions">
          <button
            class="mindmap-action"
            title={t("preview.mind-map.zoom-out")}
            aria-label={t("preview.mind-map.zoom-out")}
            onClick={() => zoomBy(-0.15)}
          >
            −
          </button>
          <button
            class="mindmap-action"
            title={t("preview.action.zoom")}
            aria-label={t("preview.action.zoom")}
            onClick={() => zoomBy(0.15)}
          >
            +
          </button>
          <button
            class="mindmap-action"
            title={t("preview.mind-map.fit")}
            aria-label={t("preview.mind-map.fit")}
            onClick={fit}
          >
            {t("preview.mind-map.fit")}
          </button>
        </span>
      </div>
      <div
        class="mindmap-viewport"
        role="tree"
        aria-label={t("preview.mind-map.canvas")}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
      >
        <div
          class="mindmap-canvas"
          style={{ transform: `translate(${offset().x}px, ${offset().y}px) scale(${zoom()})` }}
        >
          <MindBranch node={props.map.root} path="0" collapsed={collapsed()} onToggle={toggle} />
        </div>
      </div>
    </div>
  );
}

function MindBranch(props: {
  node: MindNode;
  path: string;
  collapsed: Set<string>;
  onToggle: (key: string) => void;
}) {
  const hasChildren = () => props.node.children.length > 0;
  const isCollapsed = () => props.collapsed.has(props.path);
  return (
    <div class="mindmap-node" role="treeitem" aria-expanded={hasChildren() ? !isCollapsed() : undefined}>
      <div class="mindmap-node-row">
        <Show when={hasChildren()} fallback={<span class="mindmap-toggle-spacer" />}>
          <button
            class="mindmap-toggle"
            classList={{ collapsed: isCollapsed() }}
            aria-expanded={!isCollapsed()}
            title={isCollapsed() ? t("preview.action.expand") : t("preview.action.collapse")}
            onClick={() => props.onToggle(props.path)}
          >
            <Icon descriptor={{ variant: "glyph", name: "chevron-right" }} size={10} />
          </button>
        </Show>
        <span class="mindmap-node-title" title={props.node.note ?? props.node.title}>
          {props.node.title || t("preview.mind-map.untitled")}
        </span>
      </div>
      <Show when={props.node.note}>
        <p class="mindmap-note">{props.node.note}</p>
      </Show>
      <Show when={hasChildren() && !isCollapsed()}>
        <div class="mindmap-children" role="group">
          <For each={props.node.children}>
            {(child, index) => (
              <MindBranch
                node={child}
                path={`${props.path}.${index()}`}
                collapsed={props.collapsed}
                onToggle={props.onToggle}
              />
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}
