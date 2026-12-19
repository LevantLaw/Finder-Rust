import { createEffect, createMemo, createSignal, For, onCleanup, Show } from "solid-js";
import { Icon } from "../../components/icon/Icon";
import { NativeFolderIcon } from "../../components/icon/NativeFolderIcon";
import { Select, type SelectOption } from "../../components/select/Select";
import { t } from "../../i18n";
import type { AppCandidate, DefaultApplication, DiskInfo, FileEntry, PhotoMetadata, Tag } from "../../lib/ipc";
import {
  applicationsForPath,
  appIconSrc,
  chooseApplication,
  createTag,
  defaultApplication,
  diskEject,
  diskList,
  errorText,
  fileHash,
  listTags,
  openEntries,
  openInTerminal,
  openWithApp,
  photoMetadata,
  setFileTags,
  tagsFor,
} from "../../lib/ipc";
import { formatSize } from "../file-list/format";
import { displayPath, realPath } from "../toolbar/path";
import { formatTimestamp, kindLabel } from "./format";

type AppChoice = { bundleId: string; label: string; iconBase64?: string | null };

type Props = {
  entry: FileEntry | undefined;
  currentPath: string;
  total: number;
  homePath?: string;
  onClose?: () => void;
  onEjected?: () => void;
};

/** 简介面板：展示头部、字段、EXIF、标签与快捷操作，不内嵌预览。 */
export function InfoPanel(props: Props) {
  const [hash, setHash] = createSignal<string>();
  const [hashing, setHashing] = createSignal(false);
  const [tags, setTags] = createSignal<Tag[]>([]);
  const [allTags, setAllTags] = createSignal<Tag[]>([]);
  const [tagInput, setTagInput] = createSignal("");
  const [meta, setMeta] = createSignal<PhotoMetadata>();
  const [candidates, setCandidates] = createSignal<AppCandidate[]>([]);
  const [defaultApp, setDefaultApp] = createSignal<DefaultApplication>();
  const [chosenApp, setChosenApp] = createSignal<AppChoice>();
  const [selectedApp, setSelectedApp] = createSignal("");
  const [opening, setOpening] = createSignal(false);
  const [openError, setOpenError] = createSignal<string>();
  const [volume, setVolume] = createSignal<DiskInfo>();
  const [ejecting, setEjecting] = createSignal(false);
  const [ejectError, setEjectError] = createSignal<string>();

  createEffect(() => {
    const current = props.currentPath;
    setVolume(undefined);
    setEjectError(undefined);
    if (!current.startsWith("/") || current === "/") return;
    let stale = false;
    onCleanup(() => {
      stale = true;
    });
    diskList()
      .then((list) => {
        if (!stale) setVolume(list.find((disk) => disk.path === current && disk.canEject));
      })
      .catch(() => undefined);
  });

  const ejectVolume = async () => {
    const target = volume();
    if (!target || ejecting()) return;
    setEjecting(true);
    setEjectError(undefined);
    try {
      await diskEject(target.path);
      props.onEjected?.();
    } catch (err) {
      setEjectError(errorText(err));
    } finally {
      setEjecting(false);
    }
  };

  const entryPath = () => props.entry?.path;
  const isImage = () => {
    const icon = props.entry?.icon;
    return icon?.variant === "fileType" && icon.key === "image";
  };

  const reloadTags = (path: string) => {
    tagsFor(path)
      .then(setTags)
      .catch(() => undefined);
  };

  createEffect(() => {
    const path = entryPath();
    setHash(undefined);
    setHashing(false);
    setTags([]);
    setMeta(undefined);
    setTagInput("");
    if (!path) return;
    let stale = false;
    listTags()
      .then((list) => {
        if (!stale) setAllTags(list);
      })
      .catch(() => undefined);
    tagsFor(path)
      .then((list) => {
        if (!stale) setTags(list);
      })
      .catch(() => undefined);
    if (isImage()) {
      photoMetadata(path)
        .then((info) => {
          if (!stale) setMeta(info);
        })
        .catch(() => undefined);
    }
    onCleanup(() => {
      stale = true;
    });
  });

  const computeHash = () => {
    const path = entryPath();
    if (!path || hashing()) return;
    setHashing(true);
    fileHash(path)
      .then(setHash)
      .catch(() => setHash(undefined))
      .finally(() => setHashing(false));
  };

  const copyHash = () => {
    const value = hash();
    if (value) void navigator.clipboard?.writeText(value).catch(() => undefined);
  };

  const copyPath = () => {
    const target = realPath(props.entry?.path ?? props.currentPath, props.homePath);
    void navigator.clipboard?.writeText(target).catch(() => undefined);
  };

  const addTag = async () => {
    const path = entryPath();
    const name = tagInput().trim();
    if (!path || !name) return;
    try {
      const existing = allTags().find((tag) => tag.name === name) ?? (await createTag(name, null));
      const next = tags().some((tag) => tag.id === existing.id) ? tags() : [...tags(), existing];
      await setFileTags(path, next.map((tag) => tag.id));
      setTagInput("");
      setAllTags((list) => (list.some((tag) => tag.id === existing.id) ? list : [...list, existing]));
      reloadTags(path);
    } catch {
      // 标签写入失败时保持输入内容，便于重试。
    }
  };

  const appChoices = createMemo<AppChoice[]>(() => {
    const choices: AppChoice[] = [];
    const seen = new Set<string>();
    const add = (choice: AppChoice | undefined) => {
      if (!choice || !choice.bundleId || seen.has(choice.bundleId)) return;
      seen.add(choice.bundleId);
      choices.push(choice);
    };
    const current = defaultApp();
    if (current?.bundleId) {
      add({
        bundleId: current.bundleId,
        label: current.name?.trim() || current.bundleId,
        iconBase64: current.iconBase64,
      });
    }
    for (const app of candidates()) {
      add({ bundleId: app.bundleId, label: app.name, iconBase64: app.iconBase64 });
    }
    add(chosenApp());
    return choices;
  });

  const appOptions = createMemo<SelectOption[]>(() => [
    ...appChoices().map((app) => ({
      value: app.bundleId,
      label: app.label,
      icon: appIconSrc(app.iconBase64),
    })),
    { value: "__other__", label: t("ui.755") },
  ]);

  // 切换条目时重新查询默认打开应用与该文件类型的系统候选应用。
  createEffect(() => {
    const entry = props.entry;
    setCandidates([]);
    setDefaultApp(undefined);
    setChosenApp(undefined);
    setSelectedApp("");
    setOpenError(undefined);
    if (!entry) return;
    let stale = false;
    onCleanup(() => {
      stale = true;
    });
    defaultApplication(entry.path)
      .then((info) => {
        if (stale || !info) return;
        setDefaultApp(info);
        if (info.bundleId) setSelectedApp(info.bundleId);
      })
      .catch(() => undefined);
    applicationsForPath(entry.path)
      .then((list) => {
        if (!stale) setCandidates(list);
      })
      .catch(() => undefined);
  });

  const openSelected = () => {
    const entry = props.entry;
    if (!entry || opening()) return;
    const bundleId = selectedApp();
    setOpenError(undefined);
    setOpening(true);
    const task = bundleId ? openWithApp([entry.path], bundleId) : openEntries([entry.path]);
    task
      .catch((err) => setOpenError(errorText(err)))
      .finally(() => setOpening(false));
  };

  const chooseOtherApp = () => {
    const entry = props.entry;
    if (!entry) return;
    chooseApplication()
      .then((picked) => {
        if (!picked) return;
        setChosenApp({ bundleId: picked.bundleId, label: picked.name, iconBase64: picked.iconBase64 });
        setSelectedApp(picked.bundleId);
      })
      .catch((err) => setOpenError(errorText(err)));
  };

  const folderName = () => props.currentPath.split("/").filter(Boolean).pop() ?? "/";
  const hasExif = () => {
    const info = meta();
    return !!info && (info.width != null || info.height != null || info.takenAt != null || info.latitude != null || info.longitude != null);
  };

  return (
    <aside class="info-panel">
      <header class="info-header">
        <span class="info-title">{t("info.title")}</span>
        <Show when={props.onClose}>
          <span class="info-header-actions">
            <Show when={volume()}>
              {(disk) => (
                <button
                  class="info-header-btn"
                  title={t("home.disk.eject_tooltip", disk().name)}
                  aria-label={t("disk.eject")}
                  disabled={ejecting()}
                  onClick={() => void ejectVolume()}
                >
                  <Icon descriptor={{ variant: "glyph", name: "eject" }} size={12} />
                </button>
              )}
            </Show>
            <button class="info-header-btn" title={t("info.close")} aria-label={t("info.close")} onClick={() => props.onClose?.()}>
              <Icon descriptor={{ variant: "glyph", name: "close" }} size={12} />
            </button>
          </span>
        </Show>
      </header>
      <Show
        when={props.entry}
        fallback={
          <div class="info-body">
            <div class="info-hero">
              <NativeFolderIcon path={props.currentPath} size={64} />
              <span class="info-name">{folderName()}</span>
              <span class="info-summary">{t("operation.count", props.total)}</span>
            </div>
            <dl class="info-fields">
              <div class="info-field">
                <dt>{t("ui.575")}</dt>
                <dd title={displayPath(props.currentPath, props.homePath)}>
                  {displayPath(props.currentPath, props.homePath)}
                </dd>
              </div>
              <div class="info-field">
                <dt>{t("info.items")}</dt>
                <dd>{props.total}</dd>
              </div>
            </dl>
            <Show when={ejectError()}>{(message) => <p class="info-empty info-error">{message()}</p>}</Show>
          </div>
        }
      >
        {(entry) => (
          <div class="info-body">
            <div class="info-identity">
              <span class="info-name">{entry().name}</span>
              <span class="info-summary">
                {kindLabel(entry())}
                {entry().kind === "directory" ? "" : ` · ${formatSize(entry().size)}`}
              </span>
            </div>
            <div class="info-default-app">
              <span class="info-default-app-label">{t("ui.754")}</span>
              <div class="info-default-app-row">
                <Select
                  class="info-app-select"
                  size="compact"
                  value={selectedApp()}
                  options={appOptions()}
                  disabled={opening()}
                  placeholder={t("ui.180")}
                  ariaLabel={t("ui.754")}
                  onChange={(value) => {
                    if (value === "__other__") {
                      chooseOtherApp();
                      return;
                    }
                    setSelectedApp(value);
                  }}
                />
                <button class="info-action info-open-btn" disabled={opening()} onClick={openSelected}>
                  {t("p2.contextOpen")}
                </button>
              </div>
              <Show when={openError()}>
                <p class="info-empty info-error">{openError()}</p>
              </Show>
            </div>
            <dl class="info-fields">
              <div class="info-field">
                <dt>{t("ui.444")}</dt>
                <dd>{formatTimestamp(entry().createdMs)}</dd>
              </div>
              <div class="info-field">
                <dt>{t("ui.003")}</dt>
                <dd>{formatTimestamp(entry().modifiedMs)}</dd>
              </div>
              <div class="info-field">
                <dt>{t("ui.575")}</dt>
                <dd title={entry().path}>{entry().path}</dd>
              </div>
              <div class="info-field">
                <dt>{t("ui.013")}</dt>
                <dd>{entry().kind === "directory" ? "—" : formatSize(entry().size)}</dd>
              </div>
              <div class="info-field">
                <dt>{t("ui.025")}</dt>
                <dd title={kindLabel(entry())}>{kindLabel(entry())}</dd>
              </div>
              <div class="info-field">
                <dt>{t("ui.576")}</dt>
                <dd>{formatTimestamp(entry().accessedMs)}</dd>
              </div>
              <Show when={entry().kind !== "directory"}>
                <div class="info-field">
                  <dt>SHA-256</dt>
                  <dd class="info-hash" title={hash()}>
                    <Show
                      when={hash()}
                      fallback={
                        <button class="info-link-btn" disabled={hashing()} title={t("ui.578")} onClick={computeHash}>
                          {hashing() ? "…" : t("ui.577")}
                        </button>
                      }
                    >
                      {(value) => (
                        <>
                          <span class="info-hash-value">{value().slice(0, 16)}…</span>
                          <button class="info-link-btn" title={t("ui.579")} onClick={copyHash}>
                            {t("ui.012")}
                          </button>
                        </>
                      )}
                    </Show>
                  </dd>
                </div>
              </Show>
            </dl>
            <Show when={entry().kind !== "directory"}>
              <h4 class="info-section-title">{t("info.exif")}</h4>
              <Show when={isImage() && hasExif()} fallback={<p class="info-empty">{t("info.noExif")}</p>}>
                <dl class="info-fields">
                  <Show when={meta()?.width != null && meta()?.height != null}>
                    <div class="info-field">
                      <dt>{t("info.dimensions")}</dt>
                      <dd>{meta()!.width} × {meta()!.height}</dd>
                    </div>
                  </Show>
                  <Show when={meta()?.takenAt}>
                    <div class="info-field">
                      <dt>{t("info.takenAt")}</dt>
                      <dd title={meta()!.takenAt ?? ""}>{meta()!.takenAt}</dd>
                    </div>
                  </Show>
                  <Show when={meta()?.latitude != null && meta()?.longitude != null}>
                    <div class="info-field">
                      <dt>{t("info.latitude")}</dt>
                      <dd>{meta()!.latitude!.toFixed(6)}</dd>
                    </div>
                    <div class="info-field">
                      <dt>{t("info.longitude")}</dt>
                      <dd>{meta()!.longitude!.toFixed(6)}</dd>
                    </div>
                  </Show>
                </dl>
              </Show>
            </Show>
            <h4 class="info-section-title">{t("ui.322")}</h4>
            <div class="info-tag-list">
              <For each={tags()}>
                {(tag) => (
                  <span class="info-tag">
                    <Show when={tag.color}>
                      <span class="info-tag-dot" style={{ background: tag.color }} />
                    </Show>
                    {tag.name}
                  </span>
                )}
              </For>
            </div>
            <input
              class="info-tag-input"
              value={tagInput()}
              placeholder={t("ui.582")}
              onInput={(e) => setTagInput(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void addTag();
                }
              }}
            />
            <div class="info-divider" />
            <div class="info-quick-actions">
              <button class="info-action" onClick={copyPath}>
                {t("ui.355")}
              </button>
              <button
                class="info-action"
                onClick={() => {
                  const path = props.entry?.path;
                  if (path) void openInTerminal(path).catch(() => undefined);
                }}
              >
                {t("ui.584")}
              </button>
              {/* 压缩：新后端暂无对应命令，先禁用占位。 */}
              <button class="info-action" disabled title={t("info.action.unavailable")}>
                {t("ui.354")}
              </button>
            </div>
          </div>
        )}
      </Show>
    </aside>
  );
}
