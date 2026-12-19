import { createEffect, createMemo, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { Icon } from "../../components/icon/Icon";
import { ContextMenu } from "../../components/context-menu/ContextMenu";
import type { DiskInfo, MountInfo, SidebarItem, SidebarSection, SidebarSnapshot } from "../../lib/ipc";
import {
  diskEject,
  diskList,
  errorText,
  getSetting,
  listDir,
  networkListMounts,
  networkUnmount,
  setSetting,
} from "../../lib/ipc";
import { t } from "../../i18n";
import { HOME_PATH } from "../home/HomeView";
import { cloudIconUrl, ensureCloudIcon } from "./cloud-icon-cache";
import { ensureVolumeIcons, volumeIconUrl } from "./volume-icon-cache";
import {
  GROUP_PATHS_EVENT,
  PIN_PATHS_EVENT,
  REORDER_FAVORITE_EVENT,
  startPinnedDrag,
  type PinPathsDetail,
} from "../drag-drop/drop-actions";
import { insertionForY, type DropRowRect } from "../drag-drop/drop-policy";
import {
  FAVORITE_PATH_MIME,
  FAVORITES_ORDER_KEY,
  SIDEBAR_GROUPS_KEY,
  addGroupPaths,
  addPin,
  clampWidth,
  folderName,
  insertFavoriteToken,
  insertFavoriteTokens,
  isPinToken,
  loadPrefs,
  mergeFavoriteOrder,
  moveFavoriteToken,
  parseFavoriteOrder,
  parseSidebarGroups,
  pinPathFromToken,
  pinToken,
  removeGroupPath,
  removePin,
  serializeFavoriteOrder,
  serializePrefs,
  serializeSidebarGroups,
  type SidebarGroup,
  type SidebarPrefs,
} from "./sidebar-model";

const STORAGE_KEY = "finder-rust.sidebar";
const FAVORITE_DRAG_MIME = "application/x-finder-rust-favorite";

type Props = {
  snapshot: SidebarSnapshot | undefined;
  currentPath: string;
  pins?: string[];
  onOpen: (path: string) => void;
  onPinsChange?: (pins: string[]) => void;
  onOpenSettings?: () => void;
  onOpenNetwork?: () => void;
  onOpenTools?: () => void;
  onEmptyTrash?: () => void;
  onVolumesChanged?: () => void;
};

function safeGetItem(): string | null {
  try {
    return localStorage.getItem(STORAGE_KEY);
  } catch {
    return null;
  }
}

const isCloudItem = (item: SidebarItem) => item.id.startsWith("cloud:");

/** 固定文件夹：只显示文件夹本身一行，点击进入；不再递归展开子目录。 */
function PinnedFolder(props: {
  path: string;
  currentPath: string;
  onOpen: (path: string) => void;
  onRemove?: () => void;
}) {
  return (
    <div
      class="sidebar-row"
      classList={{ active: props.currentPath === props.path }}
      data-drop-dir={props.path}
    >
      <button class="sidebar-item" title={props.path} onClick={() => props.onOpen(props.path)}>
        <Icon descriptor={{ variant: "folder", style: "default" }} size={16} />
        <span class="sidebar-label">{folderName(props.path)}</span>
      </button>
      <Show when={props.onRemove}>
        <button
          class="sidebar-unpin"
          title={t("sidebar.unpin")}
          onClick={(e) => {
            e.stopPropagation();
            props.onRemove?.();
          }}
        >
          <Icon descriptor={{ variant: "glyph", name: "pin-off" }} size={14} />
        </button>
      </Show>
    </div>
  );
}

export function Sidebar(props: Props) {
  const [prefs, setPrefs] = createSignal<SidebarPrefs>(loadPrefs(safeGetItem()));
  const [order, setOrder] = createSignal<string[]>(parseFavoriteOrder(null));
  const [orderLoaded, setOrderLoaded] = createSignal(false);
  const [groups, setGroups] = createSignal<SidebarGroup[]>([]);
  const [favoriteDrag, setFavoriteDrag] = createSignal<string | null>(null);
  const [dropTarget, setDropTarget] = createSignal<{ token: string; after: boolean } | null>(null);
  const [dropEmpty, setDropEmpty] = createSignal(false);
  const [mountDisks, setMountDisks] = createSignal<DiskInfo[]>([]);
  const [networkMounts, setNetworkMounts] = createSignal<MountInfo[]>([]);
  const [mountError, setMountError] = createSignal<string>();
  const [trashMenu, setTrashMenu] = createSignal<{ x: number; y: number }>();

  async function loadMounts() {
    const [disks, mounts] = await Promise.all([
      diskList().catch(() => [] as DiskInfo[]),
      networkListMounts().catch(() => [] as MountInfo[]),
    ]);
    setMountDisks(disks.filter((disk) => disk.canEject && disk.path !== "/"));
    setNetworkMounts(mounts);
  }

  createEffect(() => {
    const paths = networkMounts().map((mount) => mount.mountPoint);
    if (paths.length > 0) ensureVolumeIcons(paths);
  });

  createEffect(() => {
    for (const section of props.snapshot?.sections ?? []) {
      for (const item of section.items) {
        if (isCloudItem(item)) ensureCloudIcon(item);
      }
    }
  });

  async function ejectDisk(disk: DiskInfo) {
    setMountError(undefined);
    try {
      await diskEject(disk.path);
      await loadMounts();
      props.onVolumesChanged?.();
    } catch (err) {
      setMountError(errorText(err));
    }
  }

  async function ejectNetwork(mount: MountInfo) {
    setMountError(undefined);
    try {
      await networkUnmount(mount.mountPoint);
      await loadMounts();
      props.onVolumesChanged?.();
    } catch (err) {
      setMountError(errorText(err));
    }
  }

  onMount(() => {
    void loadMounts();
    const onPinPaths = (event: Event) => {
      const raw = (event as CustomEvent<string[] | PinPathsDetail>).detail;
      const detail: PinPathsDetail | undefined = Array.isArray(raw) ? { paths: raw } : raw;
      if (!detail || !Array.isArray(detail.paths) || detail.paths.length === 0) return;
      let nextPins = pins();
      for (const path of detail.paths) nextPins = addPin(nextPins, path);
      if (nextPins !== pins()) save({ ...prefs(), pins: nextPins });
      const base = mergeFavoriteOrder(order(), nextPins);
      const nextOrder = insertFavoriteTokens(
        base,
        detail.paths.map(pinToken),
        detail.targetToken ?? null,
        detail.after ?? true,
      );
      if (nextOrder.join(",") !== order().join(",")) saveOrder(nextOrder);
    };
    const onReorderFavorite = (event: Event) => {
      const detail = (event as CustomEvent<{
        paths: string[];
        targetToken: string | null;
        after: boolean;
        handled: boolean;
      }>).detail;
      if (!detail || detail.paths.length !== 1) return;
      const path = detail.paths[0]!;
      if (!pins().includes(path)) return;
      const token = pinToken(path);
      const base = mergeFavoriteOrder(order(), pins());
      const next =
        detail.targetToken === null
          ? insertFavoriteToken(base, token)
          : moveFavoriteToken(base, token, detail.targetToken, detail.after);
      if (next.join(",") !== order().join(",")) saveOrder(next);
      detail.handled = true;
    };
    const onGroupPaths = (event: Event) => {
      const detail = (event as CustomEvent<{ groupId: string; paths: string[] }>).detail;
      if (!detail || !Array.isArray(detail.paths) || detail.paths.length === 0) return;
      void (async () => {
        const directories: string[] = [];
        for (const path of detail.paths) {
          if (!path.startsWith("/")) continue;
          const isDirectory = await listDir(path, { limit: 1 })
            .then(() => true)
            .catch(() => false);
          if (isDirectory) directories.push(path);
        }
        if (directories.length === 0) return;
        const result = addGroupPaths(groups(), detail.groupId, directories);
        if (result.error) return;
        setGroups(result.groups);
        void setSetting(SIDEBAR_GROUPS_KEY, serializeSidebarGroups(result.groups)).catch(() => undefined);
      })();
    };
    window.addEventListener(PIN_PATHS_EVENT, onPinPaths);
    window.addEventListener(REORDER_FAVORITE_EVENT, onReorderFavorite);
    window.addEventListener(GROUP_PATHS_EVENT, onGroupPaths);
    onCleanup(() => {
      window.removeEventListener(PIN_PATHS_EVENT, onPinPaths);
      window.removeEventListener(REORDER_FAVORITE_EVENT, onReorderFavorite);
      window.removeEventListener(GROUP_PATHS_EVENT, onGroupPaths);
    });
    void getSetting(SIDEBAR_GROUPS_KEY)
      .then((raw) => setGroups(parseSidebarGroups(raw)))
      .catch(() => undefined);
    void getSetting(FAVORITES_ORDER_KEY)
      .then((raw) => {
        if (raw && raw.trim()) {
          const tokens = parseFavoriteOrder(raw);
          setOrder(tokens);
          const missing = tokens
            .filter(isPinToken)
            .map(pinPathFromToken)
            .filter((path) => path.startsWith("/") && !pins().includes(path));
          if (missing.length > 0) save({ ...prefs(), pins: [...pins(), ...missing] });
        }
        setOrderLoaded(true);
      })
      .catch(() => setOrderLoaded(true));
  });

  const mountCount = () => networkMounts().length;
  const pins = () => props.pins ?? prefs().pins;

  function save(next: SidebarPrefs) {
    setPrefs(next);
    props.onPinsChange?.(next.pins);
    try {
      localStorage.setItem(STORAGE_KEY, serializePrefs(next));
    } catch {
      // 存储不可用时只保留本次会话内的状态。
    }
  }

  function saveOrder(next: string[]) {
    setOrder(next);
    void setSetting(FAVORITES_ORDER_KEY, serializeFavoriteOrder(next)).catch(() => undefined);
  }

  function unpin(path: string) {
    const nextPins = pins().includes(path) ? removePin(pins(), path) : pins();
    if (nextPins !== pins()) save({ ...prefs(), pins: nextPins });
    saveOrder(mergeFavoriteOrder(order(), nextPins));
  }

  createEffect(() => {
    if (!orderLoaded()) return;
    const merged = mergeFavoriteOrder(order(), pins());
    if (merged.join(",") !== order().join(",")) {
      setOrder(merged);
      void setSetting(FAVORITES_ORDER_KEY, serializeFavoriteOrder(merged)).catch(() => undefined);
    }
  });

  function removeFromGroup(groupId: string, path: string) {
    const result = removeGroupPath(groups(), groupId, path);
    if (result.error) return;
    setGroups(result.groups);
    void setSetting(SIDEBAR_GROUPS_KEY, serializeSidebarGroups(result.groups)).catch(() => undefined);
  }

  const favoriteSection = createMemo(() =>
    props.snapshot?.sections.find((section) => section.kind === "favorites"),
  );
  const favoriteItems = createMemo(
    () => new Map((favoriteSection()?.items ?? []).map((item) => [item.id, item])),
  );
  const workbenchItem = createMemo(() =>
    favoriteSection()?.items.find((item) => item.kind === "workbench"),
  );
  const visibleFavoriteTokens = createMemo(() =>
    mergeFavoriteOrder(order(), pins()).filter((token) =>
      isPinToken(token) ? pins().includes(pinPathFromToken(token)) : favoriteItems().has(token),
    ),
  );

  function isFavoriteDrag(e: DragEvent): boolean {
    if (favoriteDrag() !== null) return true;
    const types = Array.from(e.dataTransfer?.types ?? []);
    return types.includes(FAVORITE_DRAG_MIME) || types.includes(FAVORITE_PATH_MIME);
  }

  function favoriteRowRects(container: HTMLElement): DropRowRect[] {
    const rows: DropRowRect[] = [];
    for (const el of Array.from(container.querySelectorAll<HTMLElement>("[data-favorite-token]"))) {
      const token = el.dataset.favoriteToken;
      if (!token) continue;
      const rect = el.getBoundingClientRect();
      rows.push({ token, top: rect.top, height: rect.height });
    }
    return rows;
  }

  function startFavoriteDrag(e: DragEvent, token: string) {
    setFavoriteDrag(token);
    setDropTarget(null);
    setDropEmpty(false);
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = "move";
      e.dataTransfer.setData(FAVORITE_DRAG_MIME, token);
    }
  }

  function endFavoriteDrag() {
    setFavoriteDrag(null);
    setDropTarget(null);
    setDropEmpty(false);
  }

  function handleRowDragOver(e: DragEvent, token: string) {
    if (!isFavoriteDrag(e)) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.dataTransfer) e.dataTransfer.dropEffect = favoriteDrag() !== null ? "move" : "copy";
    if (favoriteDrag() === token) {
      setDropTarget(null);
      setDropEmpty(false);
      return;
    }
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    setDropEmpty(false);
    setDropTarget({ token, after: e.clientY >= rect.top + rect.height / 2 });
  }

  function handleRowDrop(e: DragEvent, token: string) {
    if (!isFavoriteDrag(e)) return;
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    finishFavoriteDrop(e, token, e.clientY >= rect.top + rect.height / 2);
  }

  function handleFavoritesDragOver(e: DragEvent) {
    if (!isFavoriteDrag(e)) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = favoriteDrag() !== null ? "move" : "copy";
    const insertion = insertionForY(favoriteRowRects(e.currentTarget as HTMLElement), e.clientY);
    if (!insertion) {
      setDropTarget(null);
      setDropEmpty(true);
      return;
    }
    setDropEmpty(false);
    setDropTarget(insertion);
  }

  function handleFavoritesDragLeave(e: DragEvent) {
    const next = e.relatedTarget as Node | null;
    if (!next || !(e.currentTarget as HTMLElement).contains(next)) {
      setDropTarget(null);
      setDropEmpty(false);
    }
  }

  function handleFavoritesDrop(e: DragEvent) {
    if (!isFavoriteDrag(e)) return;
    const insertion = insertionForY(favoriteRowRects(e.currentTarget as HTMLElement), e.clientY);
    finishFavoriteDrop(e, insertion?.token ?? null, insertion?.after ?? true);
  }

  function finishFavoriteDrop(e: DragEvent, target: string | null, after: boolean) {
    e.preventDefault();
    e.stopPropagation();
    const source = favoriteDrag();
    if (source !== null) {
      const base = mergeFavoriteOrder(order(), pins());
      const next =
        target === null
          ? insertFavoriteToken(base, source)
          : moveFavoriteToken(base, source, target, after);
      if (next.join(",") !== order().join(",")) saveOrder(next);
    } else {
      const raw =
        e.dataTransfer?.getData(FAVORITE_PATH_MIME) || e.dataTransfer?.getData("text/plain") || "";
      const path = raw.trim();
      if (path.startsWith("/")) {
        const nextPins = addPin(pins(), path);
        if (nextPins !== pins()) save({ ...prefs(), pins: nextPins });
        const base = mergeFavoriteOrder(order(), nextPins);
        saveOrder(insertFavoriteToken(base, pinToken(path), target, after));
      }
    }
    setFavoriteDrag(null);
    setDropTarget(null);
    setDropEmpty(false);
  }

  function startResize(event: PointerEvent) {
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = prefs().width;
    const move = (e: PointerEvent) => save({ ...prefs(), width: clampWidth(startWidth + e.clientX - startX) });
    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", stop);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", stop);
  }

  const sectionTitle = (kind: SidebarSection["kind"]) =>
    kind === "favorites" ? t("sidebar.favorites") : kind === "locations" ? t("sidebar.locations") : t("sidebar.tags");

  const itemLabel = (item: SidebarItem) => (item.kind === "home" ? item.label : t(item.label));
  const itemTooltip = (item: SidebarItem) =>
    item.kind === "workbench" || item.kind === "trash" || item.kind === "home"
      ? itemLabel(item)
      : item.path ?? itemLabel(item);
  const ejectableDiskFor = (item: SidebarItem) =>
    item.kind === "volume" && item.path
      ? mountDisks().find((disk) => disk.path === item.path && disk.canEject)
      : undefined;
  const isNetworkMountPath = (path: string | undefined) =>
    !!path && networkMounts().some((mount) => mount.mountPoint === path);
  const sectionItems = (section: SidebarSection) =>
    section.kind === "locations"
      ? section.items.filter((item) => !isNetworkMountPath(item.path ?? undefined))
      : section.items;
  const itemIcon = (item: SidebarItem) => {
    if (item.kind === "volume" && item.path) {
      const disk = mountDisks().find((candidate) => candidate.path === item.path);
      if (disk) {
        return { variant: "glyph" as const, name: disk.isDiskImage ? "disk-image" : "hard-drive" };
      }
      if (item.icon.variant === "glyph" && item.icon.name === "external-drive") {
        return { variant: "glyph" as const, name: "hard-drive" };
      }
    }
    return item.icon;
  };
  const itemIconContent = (item: SidebarItem) => {
    if (isCloudItem(item)) {
      const src = () => (item.path ? cloudIconUrl(item.path) : undefined);
      return (
        <Show when={src()} fallback={<Icon descriptor={item.icon} size={16} />}>
          {(url) => <img class="icon" width="16" height="16" src={url()} alt="" />}
        </Show>
      );
    }
    if (item.kind === "volume" && item.path && isNetworkMountPath(item.path)) {
      return (
        <Show
          when={volumeIconUrl(item.path)}
          fallback={<Icon descriptor={{ variant: "glyph", name: "network" }} size={16} />}
        >
          {(url) => <img class="icon" width="16" height="16" src={url()} alt="" />}
        </Show>
      );
    }
    return <Icon descriptor={itemIcon(item)} size={16} />;
  };
  const itemContent = (item: SidebarItem) => (
    <>
      {itemIconContent(item)}
      <span class="sidebar-label">{itemLabel(item)}</span>
    </>
  );
  const itemActive = (item: SidebarItem) =>
    item.kind === "workbench" ? props.currentPath === HOME_PATH : item.path === props.currentPath;
  const openItem = (item: SidebarItem) => {
    if (item.kind === "workbench") {
      props.onOpen(HOME_PATH);
      return;
    }
    if (item.kind === "network") {
      props.onOpenNetwork?.();
      return;
    }
    if (item.path) props.onOpen(item.path);
  };

  return (
    <>
    <aside class="sidebar" style={{ width: `${prefs().width}px` }}>
      <div class="sidebar-scroll">
        <For each={props.snapshot?.sections ?? []}>
          {(section, sectionIndex) => (
            <>
              <Show when={section.kind === "tags"}>
                <Show when={mountCount() > 0}>
                  <section class="sidebar-section" data-section="mounts">
                    <header class="sidebar-section-header">
                      <span class="sidebar-section-title">
                        <span class="sidebar-section-label">{t("network.mounts")}</span>
                      </span>
                      <Show when={props.onOpenTools}>
                        <button
                          class="sidebar-header-action"
                          title={t("disk.title")}
                          onClick={() => props.onOpenTools?.()}
                        >
                          <Icon descriptor={{ variant: "glyph", name: "settings" }} size={12} />
                        </button>
                      </Show>
                    </header>
                    <Show when={mountError()}>{(message) => <p class="sidebar-empty">{message()}</p>}</Show>
                    <For each={networkMounts()}>
                      {(mount) => (
                        <div
                          class="sidebar-row sidebar-mount"
                          data-mount="network"
                          data-drop-dir={mount.mountPoint}
                          classList={{
                            active:
                              props.currentPath === mount.mountPoint ||
                              props.currentPath.startsWith(`${mount.mountPoint}/`),
                          }}
                        >
                          <button class="sidebar-item" title={mount.remote} onClick={() => props.onOpen(mount.mountPoint)}>
                            <Show
                              when={volumeIconUrl(mount.mountPoint)}
                              fallback={<Icon descriptor={{ variant: "glyph", name: "network" }} size={16} />}
                            >
                              {(src) => <img class="icon" width="16" height="16" src={src()} alt="" />}
                            </Show>
                            <span class="sidebar-label">
                              {mount.mountPoint.split("/").filter(Boolean).pop() ?? mount.mountPoint}
                            </span>
                          </button>
                          <button
                            class="sidebar-unpin"
                            title={t("network.disconnect")}
                            onClick={() => void ejectNetwork(mount)}
                          >
                            <Icon descriptor={{ variant: "glyph", name: "eject" }} size={12} />
                          </button>
                        </div>
                      )}
                    </For>
                  </section>
                </Show>
              </Show>
            <section class="sidebar-section">
              <header class="sidebar-section-header" classList={{ first: sectionIndex() === 0 }}>
                <span class="sidebar-section-title">
                  <span class="sidebar-section-label">{sectionTitle(section.kind)}</span>
                </span>
              </header>
              <Show
                when={section.kind === "favorites"}
                fallback={
                  <>
                    <For each={sectionItems(section)}>
                      {(item) => (
                        <Show
                          when={ejectableDiskFor(item)}
                          fallback={
                            <button
                              class="sidebar-row sidebar-item"
                              data-item={item.id}
                              data-drop-dir={
                                item.kind !== "trash" && item.kind !== "network" ? item.path : undefined
                              }
                              classList={{ active: itemActive(item) }}
                              title={itemTooltip(item)}
                              onClick={() => openItem(item)}
                              onContextMenu={(e) => {
                                if (item.kind === "trash") {
                                  e.preventDefault();
                                  setTrashMenu({ x: e.clientX, y: e.clientY });
                                }
                              }}
                            >
                              {itemContent(item)}
                            </button>
                          }
                        >
                          {(disk) => (
                            <div
                              class="sidebar-row sidebar-mount"
                              data-item={item.id}
                              data-drop-dir={item.path}
                              classList={{ active: itemActive(item) }}
                            >
                              <button
                                class="sidebar-item"
                                title={itemTooltip(item)}
                                onClick={() => openItem(item)}
                              >
                                {itemContent(item)}
                              </button>
                              <button
                                class="sidebar-unpin"
                                title={t("disk.eject")}
                                aria-label={t("disk.eject")}
                                onClick={() => void ejectDisk(disk())}
                              >
                                <Icon descriptor={{ variant: "glyph", name: "eject" }} size={12} />
                              </button>
                            </div>
                          )}
                        </Show>
                      )}
                    </For>
                    <Show when={section.kind === "tags" && section.items.length === 0}>
                      <p class="sidebar-empty">{t("sidebar.emptyTags")}</p>
                    </Show>
                  </>
                }
              >
                <Show when={workbenchItem()}>
                  {(item) => (
                    <button
                      class="sidebar-row sidebar-item"
                      data-item={item().id}
                      data-drop-dir={HOME_PATH}
                      classList={{ active: itemActive(item()) }}
                      title={itemTooltip(item())}
                      onClick={() => openItem(item())}
                    >
                      <Icon descriptor={item().icon} size={16} />
                      <span class="sidebar-label">{itemLabel(item())}</span>
                    </button>
                  )}
                </Show>
                <div
                  class="sidebar-favorites"
                  classList={{ "drop-empty": dropEmpty() }}
                  data-drop-pin="true"
                  onDragOver={handleFavoritesDragOver}
                  onDragLeave={handleFavoritesDragLeave}
                  onDrop={handleFavoritesDrop}
                >
                  <For each={visibleFavoriteTokens()}>
                    {(token) => (
                      <Show
                        when={isPinToken(token)}
                        fallback={
                          <Show when={favoriteItems().get(token)}>
                            {(item) => (
                              <button
                                class="sidebar-row sidebar-item sidebar-favorite-row"
                                classList={{
                                  active: itemActive(item()),
                                  "drop-before": dropTarget()?.token === token && !dropTarget()?.after,
                                  "drop-after": dropTarget()?.token === token && dropTarget()?.after,
                                }}
                                data-item={item().id}
                                data-favorite-token={token}
                                data-drop-dir={
                                  item().kind !== "trash" && item().kind !== "network"
                                    ? item().path
                                    : undefined
                                }
                                title={itemTooltip(item())}
                                draggable={true}
                                onClick={() => openItem(item())}
                                onDragStart={(e) => startFavoriteDrag(e, token)}
                                onDragEnd={endFavoriteDrag}
                                onDragOver={(e) => handleRowDragOver(e, token)}
                                onDrop={(e) => handleRowDrop(e, token)}
                                onContextMenu={(e) => {
                                  if (item().kind === "trash") {
                                    e.preventDefault();
                                    setTrashMenu({ x: e.clientX, y: e.clientY });
                                  }
                                }}
                              >
                                <Icon descriptor={item().icon} size={16} />
                                <span class="sidebar-label">{itemLabel(item())}</span>
                              </button>
                            )}
                          </Show>
                        }
                      >
                        <div
                          class="sidebar-pin sidebar-favorite-row"
                          data-favorite-token={token}
                          classList={{
                            "drop-before": dropTarget()?.token === token && !dropTarget()?.after,
                            "drop-after": dropTarget()?.token === token && dropTarget()?.after,
                          }}
                          draggable={true}
                          onDragStart={(e) => startPinnedDrag(e, pinPathFromToken(token))}
                          onDragEnd={endFavoriteDrag}
                          onDragOver={(e) => handleRowDragOver(e, token)}
                          onDrop={(e) => handleRowDrop(e, token)}
                        >
                          <PinnedFolder
                            path={pinPathFromToken(token)}
                            currentPath={props.currentPath}
                            onOpen={props.onOpen}
                            onRemove={() => unpin(pinPathFromToken(token))}
                          />
                        </div>
                      </Show>
                    )}
                  </For>
                </div>
              </Show>
            </section>
            </>
          )}
        </For>
        <For each={groups()}>
          {(group) => (
            <section class="sidebar-section" data-drop-group={group.id}>
              <header class="sidebar-section-header">
                <span class="sidebar-section-title">
                  <span class="sidebar-section-label">{group.name}</span>
                </span>
              </header>
              <For each={group.paths}>
                {(path) => (
                  <div
                    class="sidebar-pin"
                    data-drop-dir={path}
                    draggable={true}
                    onDragStart={(e) => startPinnedDrag(e, path)}
                  >
                    <PinnedFolder
                      path={path}
                      currentPath={props.currentPath}
                      onOpen={props.onOpen}
                      onRemove={() => removeFromGroup(group.id, path)}
                    />
                  </div>
                )}
              </For>
            </section>
          )}
        </For>
      </div>
      <footer class="sidebar-footer">
        <button class="sidebar-row sidebar-item" data-item="settings" title={t("sidebar.settings")} onClick={() => props.onOpenSettings?.()}>
          <Icon descriptor={{ variant: "glyph", name: "settings" }} size={16} />
          <span class="sidebar-label">{t("sidebar.settings")}</span>
        </button>
      </footer>
      <div class="sidebar-resizer" onPointerDown={startResize} />
    </aside>
    <Show when={trashMenu()}>
      {(menu) => (
        <ContextMenu
          x={menu().x}
          y={menu().y}
          onClose={() => setTrashMenu(undefined)}
          items={[
            {
              label: t("ui.362"),
              icon: { variant: "glyph", name: "delete" },
              danger: true,
              onSelect: () => props.onEmptyTrash?.(),
            },
          ]}
        />
      )}
    </Show>
    </>
  );
}
