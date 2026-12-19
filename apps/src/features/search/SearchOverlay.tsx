import { createEffect, createSignal, For, onCleanup, Show } from "solid-js";
import type { SearchHit, SearchOptions, SearchStatus, SearchStreamEvent } from "../../lib/ipc";
import {
  cancelSearch,
  errorText,
  getSetting,
  indexDirectory,
  searchStatus,
  searchStream,
} from "../../lib/ipc";
import { t } from "../../i18n";
import { parentPath } from "../toolbar/path";
import { parseBool } from "../file-list/sort";
import { PreviewPanel } from "../preview/PreviewPanel";

type Props = {
  open: boolean;
  initialScope?: "current" | "global";
  currentPath: string;
  onClose: () => void;
  onOpenDirectory: (path: string) => void;
};

type Scope = "current" | "global";

const DEFAULT_OPTIONS: SearchOptions = {
  hideSystemFiles: true,
  hideDotFiles: true,
  hideDotFolders: true,
  usePinyin: true,
  searchContent: true,
};

const STREAM_LIMIT = 500;

/** ⌘K 搜索面板：流式结果（含内容片段），支持 ext:/path:/引号短语与范围切换；回车打开所在目录。 */
export function SearchOverlay(props: Props) {
  const [query, setQuery] = createSignal("");
  const [hits, setHits] = createSignal<SearchHit[]>([]);
  const [active, setActive] = createSignal(0);
  const [error, setError] = createSignal<string>();
  const [status, setStatus] = createSignal<SearchStatus>();
  const [hasMore, setHasMore] = createSignal(false);
  const [indexing, setIndexing] = createSignal(false);
  const [scope, setScope] = createSignal<Scope>("current");
  const [searchOptions, setSearchOptions] = createSignal<SearchOptions>(DEFAULT_OPTIONS);
  const [customFolders, setCustomFolders] = createSignal<string[]>([]);
  const [indexVersion, setIndexVersion] = createSignal(0);
  let inputRef: HTMLInputElement | undefined;
  let requestSeq = 0;

  const indexFolders = async (folders: string[]) => {
    if (folders.length === 0) return;
    setIndexing(true);
    try {
      let next = await searchStatus().catch(() => undefined);
      for (const folder of folders) {
        const updated = await indexDirectory(folder).catch(() => undefined);
        if (updated) next = updated;
      }
      if (next) setStatus(next);
      setError(undefined);
      setIndexVersion((value) => value + 1);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setIndexing(false);
    }
  };

  const loadConfig = () => {
    const keys = [
      "HideSystemFiles",
      "HideDotFiles",
      "HideDotFolders",
      "SearchPinyinEnabled",
      "SearchIncludeContent",
      "global_search_custom_folders",
    ];
    Promise.all(keys.map((key) => getSetting(key).catch(() => null)))
      .then((values) => {
        setSearchOptions({
          hideSystemFiles: parseBool(values[0], true),
          hideDotFiles: parseBool(values[1], true),
          hideDotFolders: parseBool(values[2], true),
          usePinyin: parseBool(values[3], true),
          searchContent: parseBool(values[4], true),
        });
        const folders = (values[5] ?? "")
          .split("\n")
          .map((line) => line.trim())
          .filter(Boolean);
        setCustomFolders(folders);
      })
      .catch(() => undefined);
  };

  createEffect(() => {
    if (!props.open) return;
    setQuery("");
    setHits([]);
    setActive(0);
    setError(undefined);
    setHasMore(false);
    setScope(props.initialScope ?? "current");
    searchStatus()
      .then(setStatus)
      .catch(() => undefined);
    loadConfig();
    queueMicrotask(() => inputRef?.focus());
  });

  // 全局范围：当前目录 + 设置里的额外搜索位置（后端按 mtime/大小增量跳过未变文件）。
  createEffect(() => {
    if (!props.open || scope() !== "global") return;
    const folders = [props.currentPath, ...customFolders()]
      .filter(Boolean)
      .filter((value, index, list) => list.indexOf(value) === index);
    if (folders.length > 0) void indexFolders(folders);
  });

  createEffect(() => {
    if (!props.open) return;
    const text = query().trim();
    const currentScope = scope();
    const options = searchOptions();
    void indexVersion();
    if (!text) {
      setHits([]);
      setHasMore(false);
      return;
    }
    const requestId = `search-${Date.now()}-${++requestSeq}`;
    let done = false;
    const timer = setTimeout(() => {
      const root = currentScope === "current" ? props.currentPath : undefined;
      searchStream(
        { query: text, root, limit: STREAM_LIMIT, options },
        requestId,
        (event: SearchStreamEvent) => {
          setHits(event.hits);
          setStatus(event.status);
          setHasMore(event.hasMore);
          setActive((index) => Math.min(index, Math.max(event.hits.length - 1, 0)));
          setError(undefined);
          if (event.done) done = true;
        },
      )
        .catch((err) => {
          if (!done) setError(errorText(err));
        })
        .finally(() => {
          if (!done) done = true;
        });
    }, 120);
    onCleanup(() => {
      clearTimeout(timer);
      if (!done) void cancelSearch(requestId).catch(() => undefined);
    });
  });

  const activeHit = () => hits()[active()];

  const openHit = (hit: SearchHit | undefined) => {
    if (!hit) return;
    props.onOpenDirectory(parentPath(hit.path));
    props.onClose();
  };

  const buildIndex = () => {
    setIndexing(true);
    void (async () => {
      try {
        // 当前目录 + 搜索位置 global_search_custom_folders 里的额外目录。
        let next = await indexDirectory(props.currentPath);
        for (const folder of customFolders()) {
          next = await indexDirectory(folder).catch(() => next);
        }
        setStatus(next);
        setError(undefined);
        setIndexVersion((value) => value + 1);
      } catch (err) {
        setError(errorText(err));
      } finally {
        setIndexing(false);
      }
    })();
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      props.onClose();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((i) => Math.min(i + 1, Math.max(hits().length - 1, 0)));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((i) => Math.max(i - 1, 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      openHit(activeHit());
    }
  };

  return (
    <Show when={props.open}>
      <div class="modal-backdrop" onClick={(e) => e.target === e.currentTarget && props.onClose()}>
        <div class="search-overlay" role="dialog" aria-modal="true" aria-label={t("search.title")} onKeyDown={onKeyDown}>
          <header class="search-header">
            <input
              ref={inputRef}
              class="search-input"
              placeholder={t("search.placeholder")}
              value={query()}
              onInput={(e) => setQuery(e.currentTarget.value)}
            />
            <div class="search-scope" role="group" aria-label={t("search.scope")}>
              <button
                class={scope() === "current" ? "btn search-scope-active" : "btn"}
                aria-pressed={scope() === "current"}
                onClick={() => setScope("current")}
              >
                {t("search.scope.current")}
              </button>
              <button
                class={scope() === "global" ? "btn search-scope-active" : "btn"}
                aria-pressed={scope() === "global"}
                onClick={() => setScope("global")}
              >
                {t("search.scope.global")}
              </button>
            </div>
            <button class="btn" disabled={indexing()} onClick={buildIndex}>
              {indexing() ? "…" : t("search.index")}
            </button>
          </header>
          <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
          <div class="search-body">
            <div class="search-results">
              <Show when={status()}>
                {(s) => (
                  <p class="preview-hint">
                    {t("p2.searchIndexed", s().indexed)}
                    {s().roots.length > 0 ? ` · ${s().roots.join("、")}` : ""}
                    {s().scanning ? ` · ${t("search.scanning")}` : ""}
                  </p>
                )}
              </Show>
              <Show when={hasMore()}>
                <p class="preview-hint">{t("search.hasMore")}</p>
              </Show>
              <p class="preview-hint">{t("search.syntaxHint")}</p>
              <Show when={query().trim() && hits().length === 0 && !status()?.scanning}>
                <p class="preview-hint">{t("search.empty")}</p>
              </Show>
              <For each={hits()}>
                {(hit, index) => (
                  <button
                    class={index() === active() ? "search-hit active" : "search-hit"}
                    onClick={() => openHit(hit)}
                    onMouseEnter={() => setActive(index())}
                  >
                    <span class="search-hit-name">{hit.name}</span>
                    <span class="search-hit-path">{hit.path}</span>
                    <Show when={hit.snippet}>
                      <span class="search-hit-snippet">{hit.snippet}</span>
                    </Show>
                  </button>
                )}
              </For>
            </div>
            <Show when={activeHit()}>
              {(hit) => <PreviewPanel target={{ path: hit().path, name: hit().name }} />}
            </Show>
          </div>
        </div>
      </div>
    </Show>
  );
}
