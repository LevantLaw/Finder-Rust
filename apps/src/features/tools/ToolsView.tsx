import { createEffect, createSignal, For, onMount, Show } from "solid-js";
import { Select } from "../../components/select/Select";
import { t } from "../../i18n";
import type {
  DiskInfo,
  InstalledPlugin,
  PhotoAnalysis,
  PhotoMetadata,
  PluginCommand,
} from "../../lib/ipc";
import {
  convertDocument,
  convertImage,
  diskEject,
  diskList,
  errorText,
  executePluginCommand,
  getSetting,
  listPlugins,
  photoAnalyze,
  photoFolderCover,
  photoMetadata,
  pluginSetEnabled,
  refreshPlugins,
} from "../../lib/ipc";

type Props = { open: boolean; currentPath: string; onClose: () => void };

function commandTitle(command: PluginCommand): string {
  switch (command.id) {
    case "to-docx":
      return t("ui.368");
    case "to-pdf":
      return t("ui.369");
    case "to-png":
      return t("ui.370");
    case "to-jpg":
      return t("ui.371");
    default:
      return command.title;
  }
}

/** 工具面板：磁盘管理、照片元数据/AI 分析、格式转换与插件。 */
export function ToolsView(props: Props) {
  const [tab, setTab] = createSignal<"disks" | "photos" | "convert" | "plugins">("disks");
  const [disks, setDisks] = createSignal<DiskInfo[]>([]);
  const [photoPath, setPhotoPath] = createSignal("");
  const [meta, setMeta] = createSignal<PhotoMetadata>();
  const [cover, setCover] = createSignal<string>();
  const [analysis, setAnalysis] = createSignal<PhotoAnalysis>();
  const [aiEnabled, setAiEnabled] = createSignal(false);
  const [analyzing, setAnalyzing] = createSignal(false);
  const [imageInput, setImageInput] = createSignal("");
  const [imageOutput, setImageOutput] = createSignal("");
  const [imageFormat, setImageFormat] = createSignal("png");
  const [imageWidth, setImageWidth] = createSignal("");
  const [docInput, setDocInput] = createSignal("");
  const [docOutput, setDocOutput] = createSignal("");
  const [docFormat, setDocFormat] = createSignal("pdf");
  const [plugins, setPlugins] = createSignal<InstalledPlugin[]>([]);
  const [pluginFile, setPluginFile] = createSignal("");
  const [pluginOutput, setPluginOutput] = createSignal("");
  const [error, setError] = createSignal<string>();
  const [notice, setNotice] = createSignal<string>();

  const run = async (action: () => Promise<void>) => {
    setError(undefined);
    try {
      await action();
    } catch (err) {
      setError(errorText(err));
    }
  };

  const analyzePhoto = () =>
    run(async () => {
      setAnalyzing(true);
      try {
        setAnalysis(await photoAnalyze(photoPath().trim()));
      } finally {
        setAnalyzing(false);
      }
    });

  createEffect(() => {
    if (!props.open) return;
    void getSetting("ai_analysis_enabled")
      .then((value) => setAiEnabled(value?.toLowerCase() === "true"))
      .catch(() => undefined);
  });

  onMount(() => {
    void run(async () => {
      setDisks(await diskList());
    });
    void run(async () => {
      setPlugins(await listPlugins());
    });
  });

  return (
    <Show when={props.open}>
      <div class="modal-backdrop" onClick={(e) => e.target === e.currentTarget && props.onClose()}>
        <div class="network-workspace" role="dialog" aria-modal="true" aria-label={t("toolbar.more.tools")}>
          <header class="panel-header">
            <strong class="panel-title">{t("toolbar.more.tools")}</strong>
            <button class="btn" classList={{ active: tab() === "disks" }} onClick={() => setTab("disks")}>{t("disk.list")}</button>
            <button class="btn" classList={{ active: tab() === "photos" }} onClick={() => setTab("photos")}>{t("p2.tools.photos")}</button>
            <button class="btn" classList={{ active: tab() === "convert" }} onClick={() => setTab("convert")}>{t("p2.tools.convert")}</button>
            <button class="btn" classList={{ active: tab() === "plugins" }} onClick={() => setTab("plugins")}>{t("p2.tools.plugins")}</button>
            <button class="btn" onClick={props.onClose}>{t("dialog.close")}</button>
          </header>
          <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
          <Show when={notice()}>{(msg) => <p class="preview-hint">{msg()}</p>}</Show>

          <Show when={tab() === "disks"}>
            <div class="network-body">
              <div class="network-row">
                <button class="btn" onClick={() => run(async () => {
                  setDisks(await diskList());
                })}>{t("toolbar.refresh")}</button>
              </div>
              <For each={disks()}>
                {(disk) => (
                  <div class="network-row">
                    <span class="network-name">{disk.name}</span>
                    <span class="network-badge">{disk.format ?? "—"}</span>
                    <span class="network-host">
                      {t(
                        "p2.tools.diskUsage",
                        disk.path,
                        (disk.totalBytes / 1024 ** 3).toFixed(1),
                        (disk.usedPercent ?? 0).toFixed(0),
                      )}
                      {disk.isExternal ? t("p2.tools.external") : ""}
                    </span>
                    <Show when={disk.canEject}>
                      <button
                        class="btn"
                        onClick={() =>
                          run(async () => {
                            await diskEject(disk.path);
                            setDisks(await diskList());
                            setNotice(t("p2.tools.ejected", disk.name));
                          })
                        }
                      >
                        {t("disk.eject")}
                      </button>
                    </Show>
                  </div>
                )}
              </For>
            </div>
          </Show>

          <Show when={tab() === "photos"}>
            <div class="network-body">
              <div class="network-row">
                <input class="network-input" placeholder={t("p2.tools.photoPath")} value={photoPath()} onInput={(e) => setPhotoPath(e.currentTarget.value)} />
                <button
                  class="btn"
                  onClick={() =>
                    run(async () => {
                      setCover(undefined);
                      setAnalysis(undefined);
                      setMeta(await photoMetadata(photoPath().trim()));
                    })
                  }
                >
                  {t("p2.tools.readMeta")}
                </button>
                <button
                  class="btn"
                  disabled={!aiEnabled() || analyzing()}
                  title={aiEnabled() ? undefined : t("p2.tools.aiDisabled")}
                  onClick={analyzePhoto}
                >
                  {t("p2.tools.aiAnalyze")}
                </button>
                <button
                  class="btn"
                  onClick={() =>
                    run(async () => {
                      setMeta(undefined);
                      const found = await photoFolderCover(photoPath().trim());
                      setCover(found?.path);
                      setNotice(found ? t("p2.tools.cover", found.path) : t("p2.tools.noImages"));
                    })
                  }
                >
                  {t("p2.tools.pickCover")}
                </button>
              </div>
              <Show when={!aiEnabled()}>
                <p class="preview-hint">{t("p2.tools.aiDisabled")}</p>
              </Show>
              <Show when={meta()}>
                {(m) => (
                  <p class="preview-hint">
                    {t("p2.tools.meta", m().path, m().width ?? "?", m().height ?? "?", m().takenAt ?? t("p2.tools.unknown"))}
                    {m().latitude != null && m().longitude != null ? ` · ${m().latitude}, ${m().longitude}` : ""}
                  </p>
                )}
              </Show>
              <Show when={analysis()}>
                {(a) => (
                  <div class="preview-hint">
                    <Show when={a().tags.length > 0} fallback={<p>{t("p2.tools.aiNoTags")}</p>}>
                      <p>{t("p2.tools.aiTags", a().tags.join("、"))}</p>
                    </Show>
                    <Show when={a().classifications.length > 0}>
                      <p>
                        {t(
                          "p2.tools.aiClasses",
                          a()
                            .classifications.slice(0, 6)
                            .map((item) => `${item.displayName} ${Math.round((item.confidence ?? 0) * 100)}%`)
                            .join("、"),
                        )}
                      </p>
                    </Show>
                    <Show when={a().ocrText}>{(text) => <p>{t("p2.tools.aiOcr", text())}</p>}</Show>
                    <p>{t("p2.tools.aiFaces", a().faces.length)}</p>
                  </div>
                )}
              </Show>
              <Show when={cover()}>{(path) => <p class="preview-hint">{t("p2.tools.cover", path())}</p>}</Show>
            </div>
          </Show>

          <Show when={tab() === "convert"}>
            <div class="network-body">
              <h4>{t("p2.tools.imageTitle")}</h4>
              <div class="network-row">
                <input class="network-input" placeholder={t("p2.tools.imageInput")} value={imageInput()} onInput={(e) => setImageInput(e.currentTarget.value)} />
                <input class="network-input" placeholder={t("p2.tools.outputPath")} value={imageOutput()} onInput={(e) => setImageOutput(e.currentTarget.value)} />
              </div>
              <div class="network-row">
                <Select
                  class="tools-format-select"
                  size="compact"
                  value={imageFormat()}
                  options={[
                    { value: "png", label: "PNG" },
                    { value: "jpeg", label: "JPEG" },
                  ]}
                  onChange={(value) => setImageFormat(value)}
                />
                <input class="network-input tiny" placeholder={t("p2.tools.width")} value={imageWidth()} onInput={(e) => setImageWidth(e.currentTarget.value)} />
                <button
                  class="btn"
                  onClick={() =>
                    run(async () => {
                      await convertImage({
                        input: imageInput().trim(),
                        output: imageOutput().trim(),
                        format: imageFormat(),
                        width: imageWidth().trim() ? Number(imageWidth()) : null,
                        height: null,
                      });
                      setNotice(t("p2.tools.imageDone"));
                    })
                  }
                >
                  {t("ui.414")}
                </button>
              </div>
              <h4>{t("p2.tools.docTitle")}</h4>
              <div class="network-row">
                <input class="network-input" placeholder={t("p2.tools.docInput")} value={docInput()} onInput={(e) => setDocInput(e.currentTarget.value)} />
                <input class="network-input" placeholder={t("p2.tools.outputPath")} value={docOutput()} onInput={(e) => setDocOutput(e.currentTarget.value)} />
                <Select
                  class="tools-format-select"
                  size="compact"
                  value={docFormat()}
                  options={[
                    { value: "pdf", label: "PDF" },
                    { value: "docx", label: "DOCX" },
                    { value: "rtf", label: "RTF" },
                    { value: "html", label: "HTML" },
                    { value: "txt", label: "TXT" },
                  ]}
                  onChange={(value) => setDocFormat(value)}
                />
                <button
                  class="btn"
                  onClick={() =>
                    run(async () => {
                      await convertDocument({
                        input: docInput().trim(),
                        output: docOutput().trim(),
                        format: docFormat(),
                      });
                      setNotice(t("p2.tools.docDone"));
                    })
                  }
                >
                  {t("p2.tools.convertDoc")}
                </button>
              </div>
            </div>
          </Show>

          <Show when={tab() === "plugins"}>
            <div class="network-body">
              <div class="network-row">
                <input class="network-input" placeholder={t("p2.tools.pluginFile")} value={pluginFile()} onInput={(e) => setPluginFile(e.currentTarget.value)} />
                <input class="network-input" placeholder={t("p2.tools.outputDir")} value={pluginOutput()} onInput={(e) => setPluginOutput(e.currentTarget.value)} />
                <button
                  class="btn"
                  onClick={() =>
                    run(async () => {
                      setPlugins(await refreshPlugins());
                    })
                  }
                >
                  {t("toolbar.refresh")}
                </button>
              </div>
              <For each={plugins()}>
                {(plugin) => (
                  <div class="network-row">
                    <span class="network-name">
                      {plugin.manifest.name} {plugin.manifest.version}
                    </span>
                    <span class="network-badge">
                      {plugin.enabled ? t("p2.tools.pluginEnabled") : t("p2.tools.pluginDisabled")}
                    </span>
                    <button
                      class="btn"
                      onClick={() =>
                        run(async () => {
                          await pluginSetEnabled(plugin.manifest.id, !plugin.enabled);
                          setPlugins(await listPlugins());
                        })
                      }
                    >
                      {plugin.enabled ? t("p2.tools.pluginDisable") : t("p2.tools.pluginEnable")}
                    </button>
                    <Show when={plugin.lastError}>{(msg) => <span class="error">{msg()}</span>}</Show>
                    <For each={plugin.manifest.commands}>
                      {(command) => (
                        <button
                          class="btn"
                          disabled={!plugin.enabled}
                          onClick={() =>
                            run(async () => {
                              const result = await executePluginCommand({
                                pluginId: plugin.manifest.id,
                                commandId: command.id,
                                files: [
                                  {
                                    path: pluginFile().trim(),
                                    source: "local",
                                    isDirectory: false,
                                  },
                                ],
                                outputDir: pluginOutput().trim() || null,
                              });
                              setNotice(
                                result.outputs.length > 0
                                  ? `${result.message} · ${result.outputs.join(", ")}`
                                  : result.message,
                              );
                            })
                          }
                        >
                          {commandTitle(command)}
                        </button>
                      )}
                    </For>
                  </div>
                )}
              </For>
            </div>
          </Show>
        </div>
      </div>
    </Show>
  );
}
