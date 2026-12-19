import { createEffect, createSignal, Match, onCleanup, Show, Switch } from "solid-js";
import { convertFileSrc } from "@tauri-apps/api/core";
import { Icon } from "../../components/icon/Icon";
import type { FileEntry, PreviewContent } from "../../lib/ipc";
import { errorText, previewFile, quicklookOpen } from "../../lib/ipc";
import { t } from "../../i18n";
import { MindMapView } from "./MindMapView";

export type PreviewTarget = { path: string; name: string };

type Props = {
  entry?: FileEntry;
  /** 直接指定要预览的文件（搜索命中、固定预览用），优先级高于 entry。 */
  target?: PreviewTarget;
  onClose?: () => void;
};

/** 文件预览面板：位图/音视频/PDF 走资源协议，Markdown 用后端渲染好的安全 HTML，Diff 与文本直接展示。 */
export function PreviewPanel(props: Props) {
  const [content, setContent] = createSignal<PreviewContent>();
  const [error, setError] = createSignal<string>();

  const openQuickLook = (path: string) => {
    setError(undefined);
    void quicklookOpen(path).catch((err) => setError(errorText(err)));
  };

  const target = (): PreviewTarget | undefined => {
    if (props.target) return props.target;
    const entry = props.entry;
    if (entry && entry.kind !== "directory") return { path: entry.path, name: entry.name };
    return undefined;
  };

  createEffect(() => {
    const current = target();
    setContent(undefined);
    setError(undefined);
    if (!current) return;
    let stale = false;
    previewFile(current.path)
      .then((result) => {
        if (!stale) setContent(result);
      })
      .catch((err) => {
        if (!stale) setError(errorText(err));
      });
    // 用闭包标记丢弃过期结果，避免快速切换文件时先前预览覆盖新预览。
    onCleanup(() => {
      stale = true;
    });
  });

  return (
    <section class="preview-panel">
      <header class="info-header">
        <span class="info-title">{t("preview.title")}</span>
        <span class="info-header-actions">
          <Show when={target()}>
            {(current) => (
              <button
                class="info-header-btn"
                title={t("preview.quicklook.open")}
                aria-label={t("preview.quicklook.open")}
                onClick={() => openQuickLook(current().path)}
              >
                <Icon descriptor={{ variant: "glyph", name: "preview" }} size={12} />
              </button>
            )}
          </Show>
          <Show when={props.onClose}>
            <button
              class="info-header-btn"
              title={t("info.close")}
              aria-label={t("info.close")}
              onClick={() => props.onClose?.()}
            >
              <Icon descriptor={{ variant: "glyph", name: "close" }} size={12} />
            </button>
          </Show>
        </span>
      </header>
      <Show when={target()} fallback={<p class="preview-hint">{t("ui.572")}</p>}>
        {(current) => (
          <>
            <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
            <Show when={!content() && !error()}>
              <p class="preview-hint preview-loading">{t("preview.loading")}</p>
            </Show>
            <Show when={content()}>
              {(data) => (
                <div class="preview-body">
                  <Switch>
                    <Match when={data().kind === "image"}>
                      <img class="preview-media" src={convertFileSrc(data().path)} alt={current().name} />
                    </Match>
                    <Match when={data().kind === "video"}>
                      <video class="preview-media" src={convertFileSrc(data().path)} controls />
                    </Match>
                    <Match when={data().kind === "audio"}>
                      <audio src={convertFileSrc(data().path)} controls />
                    </Match>
                    <Match when={data().kind === "pdf"}>
                      <iframe class="preview-media preview-pdf" src={convertFileSrc(data().path)} title={current().name} />
                    </Match>
                    <Match when={data().kind === "markdown"}>
                      <div class="preview-markdown" innerHTML={data().html ?? ""} />
                    </Match>
                    <Match when={data().kind === "code" && data().diff}>
                      <div class="preview-diff">
                        {data().diff!.map((line) => (
                          <div class={`diff-line diff-${line.kind}`}>
                            <span class="diff-no">{line.oldNo ?? ""}</span>
                            <span class="diff-no">{line.newNo ?? ""}</span>
                            <span class="diff-text">{line.text}</span>
                          </div>
                        ))}
                      </div>
                    </Match>
                    <Match when={data().kind === "code" || data().kind === "text"}>
                      <pre class="preview-text">{data().text ?? ""}</pre>
                    </Match>
                    <Match when={data().kind === "office"}>
                      <div class="preview-office" innerHTML={data().html ?? ""} />
                    </Match>
                    <Match when={data().kind === "mindmap"}>
                      <Show
                        when={data().mindmap}
                        fallback={<p class="preview-hint">{t("preview.mind-map.unavailable")}</p>}
                      >
                        {(map) => <MindMapView map={map()} />}
                      </Show>
                    </Match>
                    <Match when={data().kind === "quickLook"}>
                      <p class="preview-hint">{t("preview.unsupported")}</p>
                      <button class="preview-action" onClick={() => openQuickLook(data().path)}>
                        {t("preview.quicklook.open")}
                      </button>
                    </Match>
                    <Match when={data().kind === "unsupported"}>
                      <p class="preview-hint">{t("preview.unsupported")}</p>
                    </Match>
                  </Switch>
                  <Show when={data().truncated}>
                    <p class="preview-hint">{t("preview.truncated")}</p>
                  </Show>
                </div>
              )}
            </Show>
          </>
        )}
      </Show>
    </section>
  );
}
