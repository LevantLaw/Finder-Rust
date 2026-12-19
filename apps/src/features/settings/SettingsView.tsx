import { createEffect, createMemo, createSignal, For, Match, Show, Switch, type JSX } from "solid-js";
import { t } from "../../i18n";
import logoUrl from "../../assets/logo.svg";
import type {
  AppCandidate,
  ColorScheme,
  DatabaseStorageStatus,
  DiagnosticsInfo,
  InstalledApp,
  MigrationStatus,
  OpenWithApp,
  PhotoAnalysisStats,
  Shortcut,
  ThemeSettings,
} from "../../lib/ipc";
import {
  addOpenWithApp,
  applicationsForExtension,
  applicationsForExtensions,
  appIconSrc,
  chooseApplication,
  chooseFolder,
  createTag,
  databaseStorageStatus,
  defaultFolderHandlerStatus,
  deleteTag,
  diagnosticsInfo,
  errorText,
  getSetting,
  getTheme,
  listInstalledApps,
  listOpenWithApps,
  listShortcuts,
  listTags,
  localsendSetAlias,
  localsendSetEnabled,
  localsendSetReceiveDirectory,
  localsendStart,
  localsendStatus,
  localsendStop,
  migrateData,
  migrationStatus,
  openUrl,
  optimizeDatabase,
  pathsForTag,
  photoAnalysisStats,
  removeOpenWithApp,
  resetAllShortcuts,
  resetShortcut,
  rollbackMigration,
  saveTheme,
  setDefaultApplicationForExtension,
  setDefaultFolderHandler,
  setFileTags,
  setSetting,
  setShortcut,
  tagsFor,
  updateOpenWithApp,
  type DefaultFolderHandlerStatus,
  type LocalSendStatus,
  type Tag,
} from "../../lib/ipc";
import { applyFontFamily, applyFontSizeTier, applyTheme, loadFontSizeTier } from "./theme-apply";
import {
  DEFAULT_FONT_FAMILY,
  DEFAULT_FONT_SIZE_TIER,
  FONT_FAMILY_KEY,
  FONT_FAMILY_OPTIONS,
  FONT_SIZE_KEY,
  FONT_SIZE_TIER_LABEL_KEYS,
  FONT_SIZE_TIERS,
  parseFontSizeTier,
} from "./font-settings";
import { viewModeSettingName, parseViewMode, type ViewMode } from "../../lib/session";
import {
  SIDEBAR_GROUPS_KEY,
  SIDEBAR_VISIBILITY_ITEMS,
  addSidebarGroup,
  deleteSidebarGroup,
  parseSidebarGroups,
  renameSidebarGroup,
  serializeSidebarGroups,
  type SidebarGroup,
} from "../sidebar/sidebar-model";
import { PANE_LAYOUTS, type PaneLayout } from "../panes/PaneLayout";
import {
  DEFAULT_HIDE,
  groupFieldSettingName,
  sortFieldSettingName,
  sortPrioritySettingName,
  parseBool,
  parseGlobalSettings,
  type GroupField,
  type HideSettings,
  type SortField,
  type SortPriority,
} from "../file-list/sort";
import { availableLanguages, FOLLOW_SYSTEM, getLanguage, saveLanguagePreference } from "../../i18n";
import { bindingFromKeyEvent, formatBindingDisplay } from "../../lib/shortcuts";
import { ConfirmDialog } from "../../components/dialogs/ConfirmDialog";
import { Select, type SelectOption } from "../../components/select/Select";
import { applyThumbnailSettings, persistThumbnailSetting, thumbnailSettings } from "../thumbnails/thumbnail-settings";
import type { ThumbnailSettingKey } from "../thumbnails/thumbnail-policy";

export type DefaultsPatch = {
  viewMode?: ViewMode;
  sortField?: SortField;
  sortAscending?: boolean;
  sortPriority?: SortPriority;
  groupField?: GroupField;
  hide?: HideSettings;
};

export type BehaviorPatch = {
  confirmTrash?: boolean;
  selectAfterPaste?: boolean;
  doubleClickGoUp?: boolean;
};

type Props = {
  open: boolean;
  onClose: () => void;
  onDefaultsChange?: (patch: DefaultsPatch) => void;
  onBehaviorChange?: (patch: BehaviorPatch) => void;
  onSidebarChange?: (id: string, visible: boolean) => void;
  onShortcutsChange?: (list: Shortcut[]) => void;
};

type Page = { key: string; labelKey: string; hintKey: string };

const PAGES: Page[] = [
  { key: "general", labelKey: "settings.general", hintKey: "p2.page.general.hint" },
  { key: "appearance", labelKey: "settings.appearance", hintKey: "p2.page.appearance.hint" },
  { key: "display", labelKey: "p2.page.display", hintKey: "p2.page.display.hint" },
  { key: "sidebar", labelKey: "p2.page.sidebar", hintKey: "p2.page.sidebar.hint" },
  { key: "files", labelKey: "p2.page.files", hintKey: "p2.page.files.hint" },
  { key: "search", labelKey: "p2.page.search", hintKey: "p2.page.search.hint" },
  { key: "openwith", labelKey: "p2.page.openwith", hintKey: "p2.page.openwith.hint" },
  { key: "integrations", labelKey: "p2.page.integrations", hintKey: "p2.page.integrations.hint" },
  { key: "shortcuts", labelKey: "p2.page.shortcuts", hintKey: "p2.page.shortcuts.hint" },
  { key: "about", labelKey: "settings.about", hintKey: "p2.page.about.hint" },
];

const SIDEBAR_AI_ITEMS = [
  { id: "ai-people", settingKey: "sidebar_show_ai_people", labelKey: "ui.203" },
  { id: "ai-categories", settingKey: "sidebar_show_ai_categories", labelKey: "ui.204" },
  { id: "ai-locations", settingKey: "sidebar_show_ai_locations", labelKey: "ui.206" },
  { id: "ai-dates", settingKey: "sidebar_show_ai_dates", labelKey: "ui.211" },
  { id: "ai-text-search", settingKey: "sidebar_show_ai_text_search", labelKey: "ui.209" },
];

const COMMON_DEFAULT_APP_EXTENSIONS = [
  ".txt", ".md", ".doc", ".docx", ".pdf", ".xls", ".xlsx", ".ppt", ".pptx",
  ".jpg", ".png", ".mp4", ".mp3", ".zip", ".html",
];

const BUILTIN_OPEN_WITH_LABELS: Record<string, string> = {
  "fkfinder.builtin.reveal-in-finder": "ui.runtime.086",
  "fkfinder.builtin.open-in-terminal": "ui.584",
};

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index += 1;
  }
  return `${value.toFixed(value >= 10 ? 0 : 1)} ${units[index]}`;
}

function Row(props: {
  label: string;
  description?: string;
  icon?: string;
  compact?: boolean;
  subRow?: boolean;
  divider?: boolean;
  children: JSX.Element;
}) {
  const classes = () =>
    `${props.compact ? "settings-compact-row" : "settings-row"}${props.subRow ? " settings-sub-row" : ""}${props.divider ? " settings-divider" : ""}`;
  return (
    <div class={classes()}>
      <div class="settings-row-text">
        <span class="settings-label-row">
          <Show when={props.icon}>{(icon) => <img class="settings-app-icon" src={icon()} alt="" />}</Show>
          <span class="settings-label">{props.label}</span>
        </span>
        <Show when={props.description}>
          <span class="settings-description">{props.description}</span>
        </Show>
      </div>
      <div class="settings-row-control">{props.children}</div>
    </div>
  );
}

function Toggle(props: { checked: boolean; disabled?: boolean; label: string; onChange: (checked: boolean) => void }) {
  return (
    <input
      class="settings-toggle"
      type="checkbox"
      role="switch"
      aria-label={props.label}
      checked={props.checked}
      disabled={props.disabled}
      onChange={(event) => props.onChange(event.currentTarget.checked)}
    />
  );
}

function Group(props: { children: JSX.Element }) {
  return <div class="settings-group">{props.children}</div>;
}

function PageIcon(props: { page: string }) {
  return (
    <svg
      class="settings-nav-icon"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.7"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <Switch>
        <Match when={props.page === "general"}>
          <path d="M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3" />
          <path d="M1 14h6M9 8h6M17 16h6" />
        </Match>
        <Match when={props.page === "appearance"}>
          <rect x="3" y="3" width="18" height="18" rx="3" />
          <circle cx="8.5" cy="8.5" r="1.5" />
          <path d="m21 15-5-5L5 21" />
        </Match>
        <Match when={props.page === "display"}>
          <rect x="3" y="4" width="18" height="14" rx="2" />
          <path d="M8 21h8M12 18v3" />
        </Match>
        <Match when={props.page === "sidebar"}>
          <rect x="3" y="4" width="18" height="16" rx="2" />
          <path d="M9 4v16" />
        </Match>
        <Match when={props.page === "files"}>
          <path d="M4 6a2 2 0 0 1 2-2h4l2 2h6a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2z" />
        </Match>
        <Match when={props.page === "search"}>
          <circle cx="11" cy="11" r="7" />
          <path d="m21 21-4.3-4.3" />
        </Match>
        <Match when={props.page === "openwith"}>
          <path d="M14 3h7v7" />
          <path d="M10 14 21 3" />
          <path d="M21 14v5a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5" />
        </Match>
        <Match when={props.page === "integrations"}>
          <path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" />
          <path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" />
        </Match>
        <Match when={props.page === "shortcuts"}>
          <rect x="2" y="6" width="20" height="12" rx="2" />
          <path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M8 14h8" />
        </Match>
        <Match when={props.page === "about"}>
          <circle cx="12" cy="12" r="9" />
          <path d="M12 11v5M12 8h.01" />
        </Match>
      </Switch>
    </svg>
  );
}

export function SettingsView(props: Props) {
  const [page, setPage] = createSignal("general");

  return (
    <Show when={props.open}>
      <div class="modal-backdrop" onClick={(e) => e.target === e.currentTarget && props.onClose()}>
        <div class="settings-window" role="dialog" aria-modal="true" aria-label={t("p2.settings.title")}>
          <header class="settings-header">
            <div class="settings-header-title">
              <span>{t("p2.settings.title")}</span>
            </div>
            <button
              class="settings-close"
              onClick={props.onClose}
              aria-label={t("dialog.close")}
              title={t("dialog.close")}
            >
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
                <path d="M6 6l12 12M18 6 6 18" />
              </svg>
            </button>
          </header>
          <div class="settings-layout">
            <nav class="settings-nav">
              <For each={PAGES}>
                {(item) => (
                  <>
                    <Show when={item.key === "about"}>
                      <div class="settings-nav-divider" aria-hidden="true" />
                    </Show>
                    <button
                      class={page() === item.key ? "settings-nav-item active" : "settings-nav-item"}
                      onClick={() => setPage(item.key)}
                    >
                      <PageIcon page={item.key} />
                      <span>{t(item.labelKey)}</span>
                    </button>
                  </>
                )}
              </For>
            </nav>
            <section class="settings-content">
              <div class="settings-page-head">
                <h2 class="settings-page-title">{t(PAGES.find((item) => item.key === page())?.labelKey ?? "settings.about")}</h2>
                <p class="preview-hint">{t(PAGES.find((item) => item.key === page())?.hintKey ?? "p2.page.general.hint")}</p>
              </div>
              <Switch>
                <Match when={page() === "general"}>
                  <GeneralPage />
                </Match>
                <Match when={page() === "appearance"}>
                  <AppearancePage />
                </Match>
                <Match when={page() === "display"}>
                  <DisplayPage onDefaultsChange={props.onDefaultsChange} />
                </Match>
                <Match when={page() === "files"}>
                  <FilesPage onBehaviorChange={props.onBehaviorChange} />
                </Match>
                <Match when={page() === "sidebar"}>
                  <SidebarPage onSidebarChange={props.onSidebarChange} />
                </Match>
                <Match when={page() === "search"}>
                  <SearchPage onDefaultsChange={props.onDefaultsChange} />
                </Match>
                <Match when={page() === "openwith"}>
                  <OpenWithPage />
                </Match>
                <Match when={page() === "integrations"}>
                  <IntegrationsPage />
                </Match>
                <Match when={page() === "shortcuts"}>
                  <ShortcutsPage onShortcutsChange={props.onShortcutsChange} />
                </Match>
                <Match when={page() === "about"}>
                  <AboutPage />
                </Match>
                <Match when={true}>
                  <p class="preview-hint">{t(PAGES.find((p) => p.key === page())?.hintKey ?? "p2.page.general.hint")}</p>
                </Match>
              </Switch>
            </section>
          </div>
        </div>
      </div>
    </Show>
  );
}

function GeneralPage() {
  const [error, setError] = createSignal<string>();
  const [pref, setPref] = createSignal(FOLLOW_SYSTEM);
  const [hideStatusBar, setHideStatusBar] = createSignal(false);
  const [photoLocation, setPhotoLocation] = createSignal(false);
  const [photoStatus, setPhotoStatus] = createSignal<string>();
  const [dbStatus, setDbStatus] = createSignal<DatabaseStorageStatus>();
  const [dbBusy, setDbBusy] = createSignal(false);
  const [dbMessage, setDbMessage] = createSignal<string>();
  const [confirmPhoto, setConfirmPhoto] = createSignal(false);
  const [managerStatus, setManagerStatus] = createSignal<DefaultFolderHandlerStatus>();
  const [managerMessage, setManagerMessage] = createSignal<string>();
  const [managerBusy, setManagerBusy] = createSignal(false);

  const refreshManager = () => {
    defaultFolderHandlerStatus()
      .then(setManagerStatus)
      .catch(() => undefined);
  };

  const managerStatusText = () => {
    const status = managerStatus();
    if (!status || status.isDefault == null || status.requiresRestart == null) {
      return t("settings.default_manager.read_failed");
    }
    if (status.isPartial) return t("settings.default_manager.partial");
    if (status.requiresRestart) {
      return t(status.isDefault ? "settings.default_manager.pending" : "settings.default_manager.restore_pending");
    }
    return managerMessage() ?? "";
  };

  const toggleManager = (checked: boolean) => {
    if (managerStatus()?.isDefault == null || managerBusy()) return;
    setManagerBusy(true);
    setManagerMessage(undefined);
    setDefaultFolderHandler(!checked)
      .then((message) => {
        setManagerMessage(message);
        refreshManager();
      })
      .catch((err) => setError(errorText(err)))
      .finally(() => setManagerBusy(false));
  };

  const refreshDb = () => {
    databaseStorageStatus()
      .then(setDbStatus)
      .catch(() => undefined);
  };

  createEffect(() => {
    Promise.all([
      getSetting("app_language").catch(() => null),
      getSetting("app.hide_status_bar_icon").catch(() => null),
      getSetting("privacy.photo-location-network").catch(() => null),
    ])
      .then(([language, hideIcon, photo]) => {
        setPref(language ?? FOLLOW_SYSTEM);
        setHideStatusBar(parseBool(hideIcon, false));
        setPhotoLocation(parseBool(photo, false));
      })
      .catch((err) => setError(errorText(err)));
    refreshDb();
    refreshManager();
  });

  const persistBool = (key: string, value: boolean) => {
    void setSetting(key, value ? "true" : "false").catch((err) => setError(errorText(err)));
  };

  const changeLanguage = (value: string) => {
    setPref(value);
    saveLanguagePreference(value).catch((err) => setError(errorText(err)));
  };

  const confirmPhotoLocation = () => {
    setConfirmPhoto(false);
    setPhotoLocation(true);
    setPhotoStatus(t("ui.runtime.100"));
    persistBool("privacy.photo-location-network", true);
  };

  const changePhotoLocation = (checked: boolean) => {
    if (checked) {
      setConfirmPhoto(true);
      return;
    }
    setPhotoLocation(false);
    setPhotoStatus(t("ui.runtime.101"));
    persistBool("privacy.photo-location-network", false);
  };

  const optimize = () => {
    setDbBusy(true);
    setDbMessage(undefined);
    optimizeDatabase()
      .then((result) => {
        setDbMessage(
          result.freedBytes > 0
            ? t("storage.optimize.done_freed", formatBytes(result.freedBytes))
            : t("storage.optimize.done"),
        );
        refreshDb();
      })
      .catch((err) => setDbMessage(t("storage.optimize.failed", errorText(err))))
      .finally(() => setDbBusy(false));
  };

  const dbStatusText = () => {
    const status = dbStatus();
    if (!status) return t("settings.database.loading");
    const total = formatBytes(status.totalBytes);
    if (status.incremental) {
      return status.freeBytes >= 16 * 1024 * 1024
        ? t("storage.status.incremental_reclaimable", total, formatBytes(status.freeBytes))
        : t("storage.status.incremental", total);
    }
    return status.freeBytes > 0
      ? t("storage.status.legacy_reclaimable", total, formatBytes(status.freeBytes))
      : t("storage.status.legacy", total);
  };

  return (
    <div class="settings-page">
      <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("settings.system")}</h3>
          <Group>
            <Row label={t("settings.language")}>
              <Select
                class="settings-select"
                size="compact"
                value={pref()}
                options={[
                  { value: FOLLOW_SYSTEM, label: t("settings.followSystem") },
                  ...availableLanguages().map((lang) => ({ value: lang.id, label: lang.nativeName })),
                ]}
                onChange={(value) => changeLanguage(value)}
              />
            </Row>
            <Row
              label={t("settings.default_manager")}
              description={`${t("settings.default_manager.description")} ${managerStatusText()}`.trim()}
              divider
            >
              <Toggle
                checked={managerStatus()?.isDefault ?? false}
                disabled={managerStatus()?.isDefault == null || managerBusy()}
                label={t("settings.default_manager")}
                onChange={toggleManager}
              />
            </Row>
            <Row
              label={t("settings.hide_status_bar_icon")}
              description={t("settings.hide_status_bar_icon.description")}
              divider
            >
              <Toggle
                checked={hideStatusBar()}
                label={t("settings.hide_status_bar_icon")}
                onChange={(checked) => {
                  setHideStatusBar(checked);
                  persistBool("app.hide_status_bar_icon", checked);
                }}
              />
            </Row>
          </Group>
      </div>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("settings.photo_location_section")}</h3>
        <Group>
          <Row label={t("settings.photo_location")} description={t("settings.photo_location.description")}>
            <Toggle
              checked={photoLocation()}
              label={t("settings.photo_location")}
              onChange={changePhotoLocation}
            />
          </Row>
        </Group>
        <Show when={photoStatus()}>{(status) => <p class="settings-description settings-note">{status()}</p>}</Show>
      </div>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("storage.section")}</h3>
        <Group>
          <Row label={t("storage.database")} description={dbStatusText()}>
            <button class="btn" disabled={dbBusy()} onClick={optimize}>
              {t("storage.optimize.button")}
            </button>
          </Row>
        </Group>
        <Show when={dbMessage()}>{(message) => <p class="settings-description settings-note">{message()}</p>}</Show>
      </div>
      <ConfirmDialog
        open={confirmPhoto()}
        title={t("ui.runtime.045")}
        message={t("ui.runtime.227")}
        confirmLabel={t("ui.150")}
        onConfirm={confirmPhotoLocation}
        onCancel={() => setConfirmPhoto(false)}
      />
    </div>
  );
}

function AppearancePage() {
  const [theme, setTheme] = createSignal<ThemeSettings>();
  const [fontFamily, setFontFamily] = createSignal(DEFAULT_FONT_FAMILY);
  const [fontSizeTier, setFontSizeTier] = createSignal(DEFAULT_FONT_SIZE_TIER);
  const [error, setError] = createSignal<string>();

  createEffect(() => {
    Promise.all([
      getTheme(),
      getSetting(FONT_FAMILY_KEY).catch(() => null),
      loadFontSizeTier(),
      getSetting("theme_mode").catch(() => null),
      getSetting("theme_settings_v1").catch(() => null),
    ])
      .then(([loaded, storedFamily, storedSize, storedMode, storedTheme]) => {
        const migrated =
          !storedTheme && (storedMode === "light" || storedMode === "dark" || storedMode === "system")
            ? { ...loaded, colorScheme: storedMode as ColorScheme }
            : loaded;
        setTheme(migrated);
        setFontFamily(storedFamily?.trim() || DEFAULT_FONT_FAMILY);
        setFontSizeTier(storedSize);
      })
      .catch((err) => setError(errorText(err)));
  });

  const patch = (next: Partial<ThemeSettings>) => {
    const current = theme();
    if (current) setTheme({ ...current, ...next });
  };

  const save = () => {
    const current = theme();
    if (!current) return;
    saveTheme(current)
      .then((saved) => {
        setTheme(saved);
        applyTheme(saved);
        setSetting("theme_mode", saved.colorScheme).catch(() => undefined);
        setError(undefined);
      })
      .catch((err) => setError(errorText(err)));
  };

  const changeFontFamily = (value: string) => {
    setFontFamily(value);
    applyFontFamily(value);
    void setSetting(FONT_FAMILY_KEY, value).catch((err) => setError(errorText(err)));
  };

  const changeFontSizeTier = (value: string) => {
    const next = parseFontSizeTier(value) ?? DEFAULT_FONT_SIZE_TIER;
    setFontSizeTier(next);
    applyFontSizeTier(next);
    void setSetting(FONT_SIZE_KEY, next).catch((err) => setError(errorText(err)));
  };

  return (
    <Show when={theme()}>
      {(current) => (
        <div class="settings-page">
          <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
          <div class="settings-section">
            <h3 class="settings-section-title">{t("ui.139")}</h3>
            <Group>
              <Row label={t("ui.236")} description={t("ui.249")}>
                <Select
                  class="settings-select"
                  size="compact"
                  value={current().colorScheme}
                  options={[
                    { value: "system", label: t("ui.248") },
                    { value: "light", label: t("ui.224") },
                    { value: "dark", label: t("ui.227") },
                  ]}
                  onChange={(value) => patch({ colorScheme: value as ColorScheme })}
                />
              </Row>
            </Group>
            <button class="btn btn-primary settings-align-end" onClick={save}>
              {t("p2.appearance.apply")}
            </button>
          </div>
          <div class="settings-section">
            <h3 class="settings-section-title">{t("ui.166")}</h3>
            <Group>
              <Row label={t("settings.font-family")}>
                <Select
                  class="settings-select"
                  size="compact"
                  value={fontFamily()}
                  options={FONT_FAMILY_OPTIONS.map((option) => ({
                    value: option.value,
                    label: option.labelKey ? t(option.labelKey) : (option.label ?? option.value),
                  }))}
                  onChange={(value) => changeFontFamily(value)}
                />
              </Row>
              <Row label={t("ui.237")} description={t("ui.157")} divider>
                <Select
                  class="settings-select"
                  size="compact"
                  value={fontSizeTier()}
                  options={FONT_SIZE_TIERS.map((tier) => ({
                    value: tier,
                    label: t(FONT_SIZE_TIER_LABEL_KEYS[tier]),
                  }))}
                  onChange={(value) => changeFontSizeTier(value)}
                />
              </Row>
            </Group>
          </div>
        </div>
      )}
    </Show>
  );
}

const VIEW_OPTIONS: { value: ViewMode; label: string }[] = [
  { value: "grid", label: "ui.011" },
  { value: "list", label: "ui.005" },
  { value: "tree", label: "ui.023" },
  { value: "columns", label: "file_list.column_view" },
  { value: "gallery", label: "file_list.gallery_view" },
];

const SORT_FIELD_OPTIONS: { value: SortField; label: string }[] = [
  { value: "name", label: "ui.010" },
  { value: "modified", label: "ui.003" },
  { value: "size", label: "ui.013" },
  { value: "type", label: "ui.025" },
];

const GROUP_FIELD_OPTIONS: { value: GroupField; label: string }[] = [
  { value: "none", label: "ui.000" },
  { value: "type", label: "ui.025" },
  { value: "modified", label: "ui.003" },
  { value: "size", label: "ui.013" },
];

const PRIORITY_OPTIONS: { value: SortPriority; label: string }[] = [
  { value: "folders", label: "ui.020" },
  { value: "files", label: "ui.019" },
  { value: "none", label: "ui.001" },
];

const SORT_DIRECTION_OPTIONS = [
  { value: "ascending", label: "sort.ascending" },
  { value: "descending", label: "sort.descending" },
];

const DISPLAY_KEYS = [
  "ViewMode",
  "SortField",
  "SortAscending",
  "SortPriority",
  "GroupField",
  "HideSystemFiles",
  "HideDotFiles",
  "HideDotFolders",
  "DefaultStartPath",
  "DefaultPaneLayout",
  "show_toolbar_tags",
  "folder_photo_covers",
  "document_thumbnails",
  "document_thumbnails_pdf",
  "document_thumbnails_office",
  "document_thumbnails_text",
  "document_thumbnails_image",
  "document_thumbnails_audio",
  "document_thumbnails_video",
] as const;

const THUMBNAIL_OPTIONS: { key: ThumbnailSettingKey; labelKey: string }[] = [
  { key: "document_thumbnails_pdf", labelKey: "settings.document-thumbnails-pdf" },
  { key: "document_thumbnails_office", labelKey: "settings.document-thumbnails-office" },
  { key: "document_thumbnails_text", labelKey: "settings.document-thumbnails-text" },
  { key: "document_thumbnails_image", labelKey: "settings.document-thumbnails-image" },
  { key: "document_thumbnails_audio", labelKey: "settings.document-thumbnails-audio" },
  { key: "document_thumbnails_video", labelKey: "settings.document-thumbnails-video" },
];

/** 浏览与显示：默认视图/排序/分组/优先、窗格布局、初始路径、隐藏开关、文件夹封面与文档缩略图。 */
function DisplayPage(props: { onDefaultsChange?: (patch: DefaultsPatch) => void }) {
  const [viewMode, setViewMode] = createSignal<ViewMode>("grid");
  const [sortField, setSortField] = createSignal<SortField>("name");
  const [sortAscending, setSortAscending] = createSignal(true);
  const [sortPriority, setSortPriority] = createSignal<SortPriority>("folders");
  const [groupField, setGroupField] = createSignal<GroupField>("type");
  const [hide, setHide] = createSignal<HideSettings>(DEFAULT_HIDE);
  const [startPath, setStartPath] = createSignal("~/Downloads/");
  const [paneLayout, setPaneLayout] = createSignal<PaneLayout>("Single");
  const [showToolbarTags, setShowToolbarTags] = createSignal(true);
  const [folderCovers, setFolderCovers] = createSignal(false);
  const [collectionsOpen, setCollectionsOpen] = createSignal(false);
  const [error, setError] = createSignal<string>();

  createEffect(() => {
    Promise.all(DISPLAY_KEYS.map((key) => getSetting(key).catch(() => null)))
      .then((values) => {
        const read = (key: (typeof DISPLAY_KEYS)[number]) => values[DISPLAY_KEYS.indexOf(key)];
        const parsed = parseGlobalSettings((key) =>
          (DISPLAY_KEYS as readonly string[]).includes(key) ? read(key as (typeof DISPLAY_KEYS)[number]) : null,
        );
        setViewMode(parseViewMode(read("ViewMode")) ?? "grid");
        setSortField(parsed.sort.sortField);
        setSortAscending(parsed.sort.sortAscending);
        setSortPriority(parsed.sort.sortPriority);
        setGroupField(parsed.sort.groupField);
        setHide(parsed.hide);
        setStartPath(read("DefaultStartPath")?.trim() || "~/Downloads/");
        setPaneLayout((read("DefaultPaneLayout") as PaneLayout) || "Single");
        setShowToolbarTags(parseBool(read("show_toolbar_tags"), true));
        setFolderCovers(parseBool(read("folder_photo_covers"), false));
        const rawThumbs: Partial<Record<ThumbnailSettingKey, string | null | undefined>> = {
          document_thumbnails: read("document_thumbnails"),
        };
        THUMBNAIL_OPTIONS.forEach(({ key }) => {
          rawThumbs[key] = read(key as (typeof DISPLAY_KEYS)[number]);
        });
        applyThumbnailSettings(rawThumbs);
      })
      .catch((err) => setError(errorText(err)));
  });

  const persist = (key: string, value: string) => {
    void setSetting(key, value).catch((err) => setError(errorText(err)));
  };

  const changeView = (value: ViewMode) => {
    setViewMode(value);
    persist("ViewMode", viewModeSettingName(value));
    props.onDefaultsChange?.({ viewMode: value });
  };

  const changeSortField = (value: SortField) => {
    setSortField(value);
    persist("SortField", sortFieldSettingName(value));
    props.onDefaultsChange?.({ sortField: value });
  };

  const changeGroupField = (value: GroupField) => {
    setGroupField(value);
    persist("GroupField", groupFieldSettingName(value));
    props.onDefaultsChange?.({ groupField: value });
  };

  const changePriority = (value: SortPriority) => {
    setSortPriority(value);
    persist("SortPriority", sortPrioritySettingName(value));
    props.onDefaultsChange?.({ sortPriority: value });
  };

  const changeAscending = (value: boolean) => {
    setSortAscending(value);
    persist("SortAscending", value ? "true" : "false");
    props.onDefaultsChange?.({ sortAscending: value });
  };

  const toggleHide = (key: keyof HideSettings, settingKey: string, checked: boolean) => {
    const next = { ...hide(), [key]: checked };
    setHide(next);
    persist(settingKey, checked ? "true" : "false");
    props.onDefaultsChange?.({ hide: next });
  };

  const saveStartPath = () => {
    const value = startPath().trim() || "~/Downloads/";
    setStartPath(value);
    persist("DefaultStartPath", value);
  };

  const pickStartPath = () => {
    chooseFolder()
      .then((path) => {
        if (!path) return;
        setStartPath(path);
        persist("DefaultStartPath", path);
      })
      .catch((err) => setError(errorText(err)));
  };

  const changeThumbnails = (key: ThumbnailSettingKey, checked: boolean) => {
    void persistThumbnailSetting(key, checked).catch((err) => setError(errorText(err)));
  };

  return (
    <div class="settings-page">
      <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("settings.defaults")}</h3>
        <Group>
          <Row label={t("ui.763")}>
            <Select
              class="settings-select"
              size="compact"
              value={viewMode()}
              options={VIEW_OPTIONS.map((option) => ({ value: option.value, label: t(option.label) }))}
              onChange={(value) => changeView(value as ViewMode)}
            />
          </Row>
          <Row label={t("ui.764")} divider>
            <Select
              class="settings-select"
              size="compact"
              value={sortField()}
              options={SORT_FIELD_OPTIONS.map((option) => ({ value: option.value, label: t(option.label) }))}
              onChange={(value) => changeSortField(value as SortField)}
            />
          </Row>
          <Row label={t("ui.765")} divider>
            <Select
              class="settings-select"
              size="compact"
              value={groupField()}
              options={GROUP_FIELD_OPTIONS.map((option) => ({ value: option.value, label: t(option.label) }))}
              onChange={(value) => changeGroupField(value as GroupField)}
            />
          </Row>
          <Row label={t("ui.016")} divider>
            <Select
              class="settings-select"
              size="compact"
              value={sortPriority()}
              options={PRIORITY_OPTIONS.map((option) => ({ value: option.value, label: t(option.label) }))}
              onChange={(value) => changePriority(value as SortPriority)}
            />
          </Row>
          <Row label={t("settings.sort-direction")} divider>
            <Select
              class="settings-select"
              size="compact"
              value={sortAscending() ? "ascending" : "descending"}
              options={SORT_DIRECTION_OPTIONS.map((option) => ({ value: option.value, label: t(option.label) }))}
              onChange={(value) => changeAscending(value === "ascending")}
            />
          </Row>
          <Row label={t("ui.766")} divider>
            <Select
              class="settings-select"
              size="compact"
              value={paneLayout()}
              options={PANE_LAYOUTS.map((layout) => ({ value: layout.key, label: t(layout.labelKey) }))}
              onChange={(value) => {
                const layout = value as PaneLayout;
                setPaneLayout(layout);
                persist("DefaultPaneLayout", layout);
              }}
            />
          </Row>
          <Row label={t("ui.767")} description={t("ui.769")} divider>
            <div class="settings-inline-group">
              <input
                class="modal-input settings-inline-input"
                value={startPath()}
                onChange={(e) => setStartPath(e.currentTarget.value)}
                onBlur={saveStartPath}
                onKeyDown={(e) => e.key === "Enter" && saveStartPath()}
              />
              <button class="btn" onClick={pickStartPath}>
                {t("ui.768")}
              </button>
            </div>
          </Row>
        </Group>
      </div>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("ui.155")}</h3>
        <Group>
          <Row label={t("tags.toolbar-visible")} divider>
            <div class="settings-inline-group">
              <button class="btn" onClick={() => setCollectionsOpen(true)}>
                {t("collections.manage_button")}
              </button>
              <Toggle
                checked={showToolbarTags()}
                label={t("tags.toolbar-visible")}
                onChange={(checked) => {
                  setShowToolbarTags(checked);
                  persist("show_toolbar_tags", checked ? "true" : "false");
                }}
              />
            </div>
          </Row>
          <Row label={t("ui.270")} description={t("ui.130")}>
            <Toggle
              checked={hide().hideSystemFiles}
              label={t("ui.270")}
              onChange={(checked) => toggleHide("hideSystemFiles", "HideSystemFiles", checked)}
            />
          </Row>
        </Group>
      </div>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("ui.011")}</h3>
        <Group>
          <Row
            label={t("ui.194")}
            description={t("ui.161")}
            divider
          >
            <Toggle
              checked={folderCovers()}
              label={t("ui.194")}
              onChange={(checked) => {
                setFolderCovers(checked);
                persist("folder_photo_covers", checked ? "true" : "false");
              }}
            />
          </Row>
          <Row label={t("settings.document-thumbnails")} description={t("settings.document-thumbnails-description")} divider>
            <Toggle
              checked={thumbnailSettings().document_thumbnails}
              label={t("settings.document-thumbnails")}
              onChange={(checked) => changeThumbnails("document_thumbnails", checked)}
            />
          </Row>
          <For each={THUMBNAIL_OPTIONS}>
            {(option, index) => (
              <Row label={t(option.labelKey)} divider={index() < THUMBNAIL_OPTIONS.length - 1} compact subRow>
                <Toggle
                  checked={thumbnailSettings()[option.key]}
                  disabled={!thumbnailSettings().document_thumbnails}
                  label={t(option.labelKey)}
                  onChange={(checked) => changeThumbnails(option.key, checked)}
                />
              </Row>
            )}
          </For>
        </Group>
      </div>
      <CollectionsManagerDialog open={collectionsOpen()} onClose={() => setCollectionsOpen(false)} />
    </div>
  );
}

/** 收藏夹（标签）管理器：新建、重命名、删除与移除成员。 */
function CollectionsManagerDialog(props: { open: boolean; onClose: () => void }) {
  const [tags, setTags] = createSignal<Tag[]>([]);
  const [members, setMembers] = createSignal<Record<string, string[]>>({});
  const [newName, setNewName] = createSignal("");
  const [editing, setEditing] = createSignal<string>();
  const [editName, setEditName] = createSignal("");
  const [expanded, setExpanded] = createSignal<string>();
  const [pendingDelete, setPendingDelete] = createSignal<Tag>();
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string>();

  const load = async () => {
    const list = await listTags();
    const entries = await Promise.all(
      list.map(async (tag) => [tag.id, await pathsForTag(tag.id).catch(() => [] as string[])] as const),
    );
    setTags(list);
    setMembers(Object.fromEntries(entries));
  };

  createEffect(() => {
    if (!props.open) return;
    setError(undefined);
    setNewName("");
    setEditing(undefined);
    setExpanded(undefined);
    void load().catch((err) => setError(errorText(err)));
  });

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(undefined);
    try {
      await action();
      await load();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  };

  const create = () =>
    run(async () => {
      const name = newName().trim();
      if (!name) return;
      await createTag(name, null);
      setNewName("");
    });

  const startRename = (tag: Tag) => {
    setEditing(tag.id);
    setEditName(tag.name);
  };

  const saveRename = (tag: Tag) =>
    run(async () => {
      const name = editName().trim();
      if (!name || name === tag.name) {
        setEditing(undefined);
        return;
      }
      const created = await createTag(name, tag.color ?? null);
      for (const path of members()[tag.id] ?? []) {
        const current = await tagsFor(path).catch(() => [] as Tag[]);
        const ids = current.map((item) => item.id).filter((id) => id !== tag.id);
        await setFileTags(path, [...new Set([...ids, created.id])]);
      }
      await deleteTag(tag.id);
      setEditing(undefined);
    });

  const removeMember = (tag: Tag, path: string) =>
    run(async () => {
      const current = await tagsFor(path).catch(() => [] as Tag[]);
      await setFileTags(
        path,
        current.map((item) => item.id).filter((id) => id !== tag.id),
      );
    });

  return (
    <>
      <Show when={props.open}>
        <div class="modal-backdrop" onClick={(e) => e.target === e.currentTarget && props.onClose()}>
          <div class="modal collections-manager" role="dialog" aria-modal="true" aria-label={t("collections.manager.title")}>
            <header class="modal-header">
              <strong class="modal-title">{t("collections.manager.title")}</strong>
              <button class="btn" onClick={props.onClose}>
                {t("dialog.close")}
              </button>
            </header>
            <div class="modal-body collections-manager-body">
              <div class="settings-inline-group">
                <input
                  class="modal-input"
                  placeholder={t("collections.new_default_name")}
                  value={newName()}
                  onInput={(e) => setNewName(e.currentTarget.value)}
                  onKeyDown={(e) => e.key === "Enter" && void create()}
                />
                <button class="btn" disabled={busy() || !newName().trim()} onClick={() => void create()}>
                  {t("collections.new")}
                </button>
              </div>
              <Show when={error()}>{(message) => <p class="error">{message()}</p>}</Show>
              <Show when={tags().length === 0}>
                <p class="settings-description">{t("collections.no_match")}</p>
              </Show>
              <For each={tags()}>
                {(tag) => (
                  <div class="collections-manager-item">
                    <div class="settings-row">
                      <div class="settings-row-text">
                        <Show
                          when={editing() === tag.id}
                          fallback={<span class="settings-label">{tag.name}</span>}
                        >
                          <input
                            class="modal-input"
                            value={editName()}
                            onInput={(e) => setEditName(e.currentTarget.value)}
                            onKeyDown={(e) => e.key === "Enter" && void saveRename(tag)}
                          />
                        </Show>
                        <span class="settings-description">
                          {t("collections.members", (members()[tag.id] ?? []).length)}
                        </span>
                      </div>
                      <div class="settings-row-control settings-inline-group">
                        <Show
                          when={editing() === tag.id}
                          fallback={
                            <button class="btn" disabled={busy()} onClick={() => startRename(tag)}>
                              {t("collections.edit")}
                            </button>
                          }
                        >
                          <button class="btn" disabled={busy()} onClick={() => void saveRename(tag)}>
                            {t("dialog.confirm")}
                          </button>
                        </Show>
                        <button
                          class="btn"
                          disabled={busy()}
                          onClick={() => setExpanded(expanded() === tag.id ? undefined : tag.id)}
                        >
                          {expanded() === tag.id ? t("dialog.close") : t("collections.members_button")}
                        </button>
                        <button class="btn" disabled={busy()} onClick={() => setPendingDelete(tag)}>
                          {t("collections.delete_button")}
                        </button>
                      </div>
                    </div>
                    <Show when={expanded() === tag.id}>
                      <Show
                        when={(members()[tag.id] ?? []).length > 0}
                        fallback={<p class="settings-description settings-note">{t("collections.members_empty")}</p>}
                      >
                        <For each={members()[tag.id] ?? []}>
                          {(path) => (
                            <div class="settings-row settings-compact-row">
                              <div class="settings-row-text">
                                <span class="settings-description">{path}</span>
                              </div>
                              <div class="settings-row-control">
                                <button class="btn" disabled={busy()} onClick={() => void removeMember(tag, path)}>
                                  {t("settings.remove")}
                                </button>
                              </div>
                            </div>
                          )}
                        </For>
                      </Show>
                    </Show>
                  </div>
                )}
              </For>
            </div>
          </div>
        </div>
      </Show>
      <ConfirmDialog
        open={pendingDelete() !== undefined}
        title={t("collections.delete_button")}
        message={t("collections.delete_confirm", pendingDelete()?.name ?? "")}
        confirmLabel={t("collections.delete_button")}
        onConfirm={() => {
          const tag = pendingDelete();
          setPendingDelete(undefined);
          if (tag) void run(() => deleteTag(tag.id));
        }}
        onCancel={() => setPendingDelete(undefined)}
      />
    </>
  );
}

/** 文件：文件操作习惯与并行任务数。 */
function FilesPage(props: { onBehaviorChange?: (patch: BehaviorPatch) => void }) {
  const [confirmTrash, setConfirmTrash] = createSignal(true);
  const [selectAfterPaste, setSelectAfterPaste] = createSignal(true);
  const [doubleClickUp, setDoubleClickUp] = createSignal(false);
  const [concurrency, setConcurrency] = createSignal(2);
  const [error, setError] = createSignal<string>();

  createEffect(() => {
    Promise.all([
      getSetting("confirm_before_trash").catch(() => null),
      getSetting("select_after_paste").catch(() => null),
      getSetting("double_click_empty_area_go_up").catch(() => null),
      getSetting("FileTaskConcurrency").catch(() => null),
    ])
      .then(([confirm, select, doubleClick, taskCount]) => {
        setConfirmTrash(parseBool(confirm, true));
        setSelectAfterPaste(parseBool(select, true));
        setDoubleClickUp(parseBool(doubleClick, false));
        const parsedCount = Number(taskCount);
        setConcurrency(Number.isFinite(parsedCount) && parsedCount >= 1 ? Math.min(4, Math.round(parsedCount)) : 2);
      })
      .catch((err) => setError(errorText(err)));
  });

  const persistBool = (key: string, value: boolean) => {
    void setSetting(key, value ? "true" : "false").catch((err) => setError(errorText(err)));
  };

  const changeConcurrency = (raw: string) => {
    const parsed = Number(raw);
    const value = Number.isFinite(parsed) ? Math.min(4, Math.max(1, Math.round(parsed))) : 2;
    setConcurrency(value);
    void setSetting("FileTaskConcurrency", String(value)).catch((err) => setError(errorText(err)));
  };

  return (
    <div class="settings-page">
      <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("settings.file_operations")}</h3>
        <Group>
          <Row label={t("tasks.concurrency")} divider>
            <input
              class="modal-input settings-number-input"
              type="number"
              min="1"
              max="4"
              value={concurrency()}
              onChange={(e) => changeConcurrency(e.currentTarget.value)}
            />
          </Row>
          <Row label={t("settings.select_after_paste")} description={t("settings.select_after_paste.description")} divider>
            <Toggle
              checked={selectAfterPaste()}
              label={t("settings.select_after_paste")}
              onChange={(checked) => {
                setSelectAfterPaste(checked);
                persistBool("select_after_paste", checked);
                props.onBehaviorChange?.({ selectAfterPaste: checked });
              }}
            />
          </Row>
          <Row label={t("settings.confirm_trash")} description={t("settings.confirm_trash.description")} divider>
            <Toggle
              checked={confirmTrash()}
              label={t("settings.confirm_trash")}
              onChange={(checked) => {
                setConfirmTrash(checked);
                persistBool("confirm_before_trash", checked);
                props.onBehaviorChange?.({ confirmTrash: checked });
              }}
            />
          </Row>
          <Row label={t("settings.double_click_up")} description={t("settings.double_click_up.description")}>
            <Toggle
              checked={doubleClickUp()}
              label={t("settings.double_click_up")}
              onChange={(checked) => {
                setDoubleClickUp(checked);
                persistBool("double_click_empty_area_go_up", checked);
                props.onBehaviorChange?.({ doubleClickGoUp: checked });
              }}
            />
          </Row>
        </Group>
      </div>
    </div>
  );
}

/** 侧边栏：内建入口、位置与 AI 分类显示开关。 */
function SidebarPage(props: {
  onSidebarChange?: (id: string, visible: boolean) => void;
}) {
  const [visible, setVisible] = createSignal<Record<string, boolean>>({});
  const [groups, setGroups] = createSignal<SidebarGroup[]>([]);
  const [newGroupName, setNewGroupName] = createSignal("");
  const [renaming, setRenaming] = createSignal<string>();
  const [renameName, setRenameName] = createSignal("");
  const [pendingDeleteGroup, setPendingDeleteGroup] = createSignal<SidebarGroup>();
  const [groupMessage, setGroupMessage] = createSignal<string>();
  const [error, setError] = createSignal<string>();

  const saveGroups = (next: SidebarGroup[]) => {
    setGroups(next);
    void setSetting(SIDEBAR_GROUPS_KEY, serializeSidebarGroups(next)).catch((err) => setGroupMessage(errorText(err)));
  };

  const groupErrorText = (code: string) =>
    code === "invalid"
      ? t("sidebar.groups.invalid_name")
      : code === "duplicate"
        ? t("sidebar.groups.duplicate_name")
        : t("sidebar.groups.not_found");

  const createGroup = () => {
    const result = addSidebarGroup(groups(), newGroupName());
    if (result.error) {
      setGroupMessage(groupErrorText(result.error));
      return;
    }
    setGroupMessage(undefined);
    setNewGroupName("");
    saveGroups(result.groups);
  };

  const saveRenameGroup = (id: string) => {
    const result = renameSidebarGroup(groups(), id, renameName());
    if (result.error) {
      setGroupMessage(groupErrorText(result.error));
      return;
    }
    setGroupMessage(undefined);
    setRenaming(undefined);
    saveGroups(result.groups);
  };

  const allKeys = () => [
    ...SIDEBAR_VISIBILITY_ITEMS.map((item) => item.settingKey),
    ...SIDEBAR_AI_ITEMS.map((item) => item.settingKey),
  ];

  createEffect(() => {
    Promise.all(allKeys().map((key) => getSetting(key).catch(() => null)))
      .then((values) => {
        const next: Record<string, boolean> = {};
        allKeys().forEach((key, index) => {
          next[key] = parseBool(values[index], true);
        });
        setVisible(next);
      })
      .catch((err) => setError(errorText(err)));
    void getSetting(SIDEBAR_GROUPS_KEY)
      .then((raw) => setGroups(parseSidebarGroups(raw)))
      .catch(() => undefined);
  });

  const toggle = (id: string | undefined, settingKey: string, checked: boolean) => {
    setVisible((prev) => ({ ...prev, [settingKey]: checked }));
    void setSetting(settingKey, checked ? "true" : "false").catch((err) => setError(errorText(err)));
    if (id) props.onSidebarChange?.(id, checked);
  };

  const favorites = () => SIDEBAR_VISIBILITY_ITEMS.filter((item) => item.settingKey !== "sidebar_show_macintosh_hd");
  const locations = () => SIDEBAR_VISIBILITY_ITEMS.filter((item) => item.settingKey === "sidebar_show_macintosh_hd");

  return (
    <div class="settings-page">
      <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("ui.192")}</h3>
        <Group>
          <For each={favorites()}>
            {(item, index) => (
              <Row label={t(item.labelKey)} compact divider={index() < favorites().length - 1}>
                <Toggle
                  checked={visible()[item.settingKey] ?? true}
                  label={t(item.labelKey)}
                  onChange={(checked) => toggle(item.id, item.settingKey, checked)}
                />
              </Row>
            )}
          </For>
        </Group>
      </div>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("ui.145")}</h3>
        <Group>
          <For each={locations()}>
            {(item) => (
              <Row label={t(item.labelKey)} compact>
                <Toggle
                  checked={visible()[item.settingKey] ?? true}
                  label={t(item.labelKey)}
                  onChange={(checked) => toggle(item.id, item.settingKey, checked)}
                />
              </Row>
            )}
          </For>
        </Group>
      </div>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("ui.131")}</h3>
        <Group>
          <For each={SIDEBAR_AI_ITEMS}>
            {(item, index) => (
              <Row label={t(item.labelKey)} compact divider={index() < SIDEBAR_AI_ITEMS.length - 1}>
                <Toggle
                  checked={visible()[item.settingKey] ?? true}
                  label={t(item.labelKey)}
                  onChange={(checked) => toggle(undefined, item.settingKey, checked)}
                />
              </Row>
            )}
          </For>
        </Group>
      </div>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("sidebar.groups.title")}</h3>
        <Group>
          <Row label={t("sidebar.groups.title")} description={t("sidebar.groups.manage_hint")}>
            <div class="settings-inline-group">
              <input
                class="modal-input settings-inline-input"
                placeholder={t("sidebar.groups.name")}
                value={newGroupName()}
                onInput={(e) => setNewGroupName(e.currentTarget.value)}
                onKeyDown={(e) => e.key === "Enter" && createGroup()}
              />
              <button class="btn" disabled={!newGroupName().trim()} onClick={createGroup}>
                {t("sidebar.groups.add")}
              </button>
            </div>
          </Row>
          <For each={groups()}>
            {(group) => (
              <Row
                label={group.name}
                description={t("collections.members", group.paths.length)}
                compact
              >
                <div class="settings-inline-group">
                  <Show
                    when={renaming() === group.id}
                    fallback={
                      <button
                        class="btn"
                        onClick={() => {
                          setRenaming(group.id);
                          setRenameName(group.name);
                        }}
                      >
                        {t("sidebar.groups.rename")}
                      </button>
                    }
                  >
                    <input
                      class="modal-input settings-inline-input"
                      value={renameName()}
                      onInput={(e) => setRenameName(e.currentTarget.value)}
                      onKeyDown={(e) => e.key === "Enter" && saveRenameGroup(group.id)}
                    />
                    <button class="btn" onClick={() => saveRenameGroup(group.id)}>
                      {t("dialog.confirm")}
                    </button>
                  </Show>
                  <button class="btn" onClick={() => setPendingDeleteGroup(group)}>
                    {t("sidebar.groups.delete")}
                  </button>
                </div>
              </Row>
            )}
          </For>
        </Group>
        <Show when={groupMessage()}>{(message) => <p class="error">{message()}</p>}</Show>
      </div>
      <ConfirmDialog
        open={pendingDeleteGroup() !== undefined}
        title={t("sidebar.groups.delete")}
        message={t("sidebar.groups.delete_message", pendingDeleteGroup()?.name ?? "")}
        confirmLabel={t("sidebar.groups.delete")}
        onConfirm={() => {
          const group = pendingDeleteGroup();
          setPendingDeleteGroup(undefined);
          if (!group) return;
          const result = deleteSidebarGroup(groups(), group.id);
          if (result.error) setGroupMessage(groupErrorText(result.error));
          else saveGroups(result.groups);
        }}
        onCancel={() => setPendingDeleteGroup(undefined)}
      />
    </div>
  );
}

/** 搜索：全局搜索额外索引的文件夹列表，存 global_search_custom_folders（换行分隔）。 */
function SearchPage(props: { onDefaultsChange?: (patch: DefaultsPatch) => void }) {
  const [folders, setFolders] = createSignal<string[]>([]);
  const [input, setInput] = createSignal("");
  const [error, setError] = createSignal<string>();
  const [pinyin, setPinyin] = createSignal(true);
  const [content, setContent] = createSignal(true);
  const [hideSystem, setHideSystem] = createSignal(true);
  const [hideDotFiles, setHideDotFiles] = createSignal(true);
  const [hideDotFolders, setHideDotFolders] = createSignal(true);

  createEffect(() => {
    Promise.all([
      getSetting("global_search_custom_folders").catch(() => null),
      getSetting("SearchPinyinEnabled").catch(() => null),
      getSetting("SearchIncludeContent").catch(() => null),
      getSetting("HideSystemFiles").catch(() => null),
      getSetting("HideDotFiles").catch(() => null),
      getSetting("HideDotFolders").catch(() => null),
    ])
      .then(([raw, pinyinRaw, contentRaw, hideSystemRaw, hideDotFilesRaw, hideDotFoldersRaw]) => {
        const loaded = (raw ?? "")
          .split("\n")
          .map((line) => line.trim())
          .filter(Boolean);
        // 清掉早期版本自动加入的默认目录。
        const defaultFolders = new Set(["/Applications", "/System/Applications"]);
        const filtered = loaded.filter(
          (path) => !defaultFolders.has(path) && !/^\/Users\/[^/]+\/Applications$/.test(path),
        );
        setFolders(filtered);
        setPinyin(parseBool(pinyinRaw, true));
        setContent(parseBool(contentRaw, true));
        setHideSystem(parseBool(hideSystemRaw, true));
        setHideDotFiles(parseBool(hideDotFilesRaw, true));
        setHideDotFolders(parseBool(hideDotFoldersRaw, true));
        if (filtered.length !== loaded.length) {
          void setSetting("global_search_custom_folders", filtered.join("\n")).catch(() => undefined);
        }
      })
      .catch((err) => setError(errorText(err)));
  });

  const persistBool = (key: string, value: boolean) => {
    void setSetting(key, value ? "true" : "false").catch((err) => setError(errorText(err)));
  };

  /** 三个可见性开关与快捷键共用同一组设置键，修改后立即同步到已打开的窗格。 */
  const changeHide = (
    key: "hideSystemFiles" | "hideDotFiles" | "hideDotFolders",
    settingKey: string,
    checked: boolean,
  ) => {
    if (key === "hideSystemFiles") setHideSystem(checked);
    else if (key === "hideDotFiles") setHideDotFiles(checked);
    else setHideDotFolders(checked);
    persistBool(settingKey, checked);
    props.onDefaultsChange?.({
      hide: {
        hideSystemFiles: key === "hideSystemFiles" ? checked : hideSystem(),
        hideDotFiles: key === "hideDotFiles" ? checked : hideDotFiles(),
        hideDotFolders: key === "hideDotFolders" ? checked : hideDotFolders(),
      },
    });
  };

  const save = (next: string[]) => {
    setFolders(next);
    void setSetting("global_search_custom_folders", next.join("\n")).catch((err) => setError(errorText(err)));
  };

  const add = (value: string) => {
    const trimmed = value.trim();
    if (!trimmed || folders().includes(trimmed)) return;
    save([...folders(), trimmed]);
    setInput("");
  };

  const pick = () => {
    chooseFolder()
      .then((path) => path && add(path))
      .catch((err) => setError(errorText(err)));
  };

  return (
    <div class="settings-page">
      <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
      <div class="settings-section">
        <div class="settings-section-head">
          <h3 class="settings-section-title">{t("ui.190")}</h3>
          <button class="btn" onClick={pick}>
            {t("ui.229")}
          </button>
        </div>
        <Group>
          <div class="settings-search-add">
            <input
              class="modal-input settings-inline-input"
              value={input()}
              placeholder="/Users/me/Documents"
              onInput={(e) => setInput(e.currentTarget.value)}
              onKeyDown={(e) => e.key === "Enter" && add(input())}
            />
            <button class="btn" onClick={() => add(input())}>
              {t("ui.229")}
            </button>
          </div>
          <Show when={folders().length === 0}>
            <div class="settings-empty-inline">
              <span class="settings-label">{t("ui.170")}</span>
              <span class="settings-description">{t("ui.233")}</span>
            </div>
          </Show>
          <For each={folders()}>
            {(folder, index) => (
              <Row label={folder} compact divider={index() < folders().length - 1}>
                <button class="btn" onClick={() => save(folders().filter((item) => item !== folder))}>
                  {t("settings.remove")}
                </button>
              </Row>
            )}
          </For>
        </Group>
        <p class="settings-description settings-note">{t("ui.253")}</p>
      </div>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("search.options.title")}</h3>
        <Group>
          <Row label={t("search.option.pinyin")} description={t("search.option.pinyin.desc")} divider>
            <Toggle
              checked={pinyin()}
              label={t("search.option.pinyin")}
              onChange={(checked) => {
                setPinyin(checked);
                persistBool("SearchPinyinEnabled", checked);
              }}
            />
          </Row>
          <Row label={t("search.option.content")} description={t("search.option.content.desc")} divider>
            <Toggle
              checked={content()}
              label={t("search.option.content")}
              onChange={(checked) => {
                setContent(checked);
                persistBool("SearchIncludeContent", checked);
              }}
            />
          </Row>
          <Row label={t("search.option.hideSystem")} divider>
            <Toggle
              checked={hideSystem()}
              label={t("search.option.hideSystem")}
              onChange={(checked) => changeHide("hideSystemFiles", "HideSystemFiles", checked)}
            />
          </Row>
          <Row label={t("search.option.hideDotFiles")} divider>
            <Toggle
              checked={hideDotFiles()}
              label={t("search.option.hideDotFiles")}
              onChange={(checked) => changeHide("hideDotFiles", "HideDotFiles", checked)}
            />
          </Row>
          <Row label={t("search.option.hideDotFolders")}>
            <Toggle
              checked={hideDotFolders()}
              label={t("search.option.hideDotFolders")}
              onChange={(checked) => changeHide("hideDotFolders", "HideDotFolders", checked)}
            />
          </Row>
        </Group>
      </div>
    </div>
  );
}

function displayOpenWithLabel(app: OpenWithApp): string {
  const key = BUILTIN_OPEN_WITH_LABELS[app.bundleId];
  return key ? t(key) : app.label;
}

type DefaultAppRow = { loading: boolean; apps: AppCandidate[] };

/** 上次成功加载的默认应用候选；再次打开设置页时先显示缓存，同时后台刷新。 */
let cachedDefaultApps: Record<string, AppCandidate[]> | undefined;

/** 打开方式：已配置应用列表（open_with_apps 表）、已安装应用选择器与按扩展名的默认应用映射。 */
function OpenWithPage() {
  const [apps, setApps] = createSignal<OpenWithApp[]>([]);
  const [installed, setInstalled] = createSignal<InstalledApp[]>([]);
  const [search, setSearch] = createSignal("");
  const [showPicker, setShowPicker] = createSignal(false);
  const [loading, setLoading] = createSignal(false);
  const [error, setError] = createSignal<string>();
  const [defaultRows, setDefaultRows] = createSignal<Record<string, DefaultAppRow>>({});
  const [defaultError, setDefaultError] = createSignal<string>();

  const load = () => {
    listOpenWithApps()
      .then(setApps)
      .catch((err) => setError(errorText(err)));
  };

  const loadDefaultApps = () => {
    const cached = cachedDefaultApps;
    const initial: Record<string, DefaultAppRow> = {};
    for (const extension of COMMON_DEFAULT_APP_EXTENSIONS) {
      const list = cached?.[extension];
      initial[extension] = list ? { loading: false, apps: list } : { loading: true, apps: [] };
    }
    setDefaultRows(initial);
    applicationsForExtensions(COMMON_DEFAULT_APP_EXTENSIONS)
      .then((lists) => {
        const nextCache: Record<string, AppCandidate[]> = {};
        COMMON_DEFAULT_APP_EXTENSIONS.forEach((extension, index) => {
          nextCache[extension] = lists[index] ?? [];
        });
        cachedDefaultApps = nextCache;
        setDefaultRows((prev) => {
          const next = { ...prev };
          for (const extension of COMMON_DEFAULT_APP_EXTENSIONS) {
            next[extension] = { loading: false, apps: nextCache[extension] ?? [] };
          }
          return next;
        });
      })
      .catch((err) => {
        setDefaultRows((prev) => {
          const next = { ...prev };
          for (const extension of COMMON_DEFAULT_APP_EXTENSIONS) {
            next[extension] = { loading: false, apps: prev[extension]?.apps ?? [] };
          }
          return next;
        });
        setDefaultError(errorText(err));
      });
  };

  const refreshDefault = (extension: string) => {
    setDefaultRows((prev) => ({
      ...prev,
      [extension]: { loading: true, apps: prev[extension]?.apps ?? [] },
    }));
    applicationsForExtension(extension)
      .then((list) => {
        if (cachedDefaultApps) cachedDefaultApps[extension] = list;
        setDefaultRows((prev) => ({ ...prev, [extension]: { loading: false, apps: list } }));
      })
      .catch((err) => {
        setDefaultRows((prev) => ({
          ...prev,
          [extension]: { loading: false, apps: prev[extension]?.apps ?? [] },
        }));
        setDefaultError(errorText(err));
      });
  };

  createEffect(() => {
    load();
    loadDefaultApps();
  });

  const openPicker = () => {
    setShowPicker((prev) => !prev);
    if (installed().length > 0 || loading()) return;
    setLoading(true);
    listInstalledApps(true)
      .then(setInstalled)
      .catch((err) => setError(errorText(err)))
      .finally(() => setLoading(false));
  };

  const filteredInstalled = createMemo(() => {
    const configured = new Set(apps().map((app) => app.bundleId));
    const query = search().trim().toLowerCase();
    return installed().filter(
      (app) =>
        !configured.has(app.bundleId) &&
        (!query || app.name.toLowerCase().includes(query) || app.bundleId.toLowerCase().includes(query)),
    );
  });

  const add = (app: InstalledApp) => {
    addOpenWithApp(app.bundleId, app.name, true)
      .then((next) => {
        setApps(next);
        setSearch("");
      })
      .catch((err) => setError(errorText(err)));
  };

  const toggleTopLevel = (app: OpenWithApp, checked: boolean) => {
    updateOpenWithApp(app.id, null, checked)
      .then(setApps)
      .catch((err) => setError(errorText(err)));
  };

  const remove = (app: OpenWithApp) => {
    removeOpenWithApp(app.id)
      .then(setApps)
      .catch((err) => setError(errorText(err)));
  };

  const defaultOptions = (extension: string): SelectOption[] => {
    const list = defaultRows()[extension]?.apps ?? [];
    const options: SelectOption[] = list.map((app) => ({
      value: app.bundleId,
      label: app.name,
      icon: appIconSrc(app.iconBase64),
    }));
    options.push({ value: "__other__", label: t("ui.755") });
    return options;
  };

  const currentDefault = (extension: string): string =>
    defaultRows()[extension]?.apps[0]?.bundleId ?? "";

  const applyDefault = (extension: string, bundleId: string) => {
    setDefaultApplicationForExtension(extension, bundleId)
      .then((ok) => {
        if (ok) refreshDefault(extension);
        else setDefaultError(t("operation.item.Failed"));
      })
      .catch((err) => setDefaultError(errorText(err)));
  };

  const changeDefault = (extension: string, value: string) => {
    if (value === "__other__") {
      chooseApplication()
        .then((picked) => {
          if (picked) applyDefault(extension, picked.bundleId);
        })
        .catch((err) => setDefaultError(errorText(err)));
      return;
    }
    applyDefault(extension, value);
  };

  return (
    <div class="settings-page">
      <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
      <div class="settings-section">
        <div class="settings-section-head">
          <h3 class="settings-section-title">{t("ui.156")}</h3>
          <button class="btn" onClick={openPicker}>
            {t("ui.231")}
          </button>
        </div>
        <Show when={showPicker()}>
          <Group>
            <div class="settings-picker">
              <input
                class="modal-input settings-inline-input"
                placeholder={t("ui.188")}
                value={search()}
                onInput={(e) => setSearch(e.currentTarget.value)}
              />
              <Show when={loading()}>
                <p class="settings-description">{t("ui.223")}</p>
              </Show>
              <Show when={!loading() && filteredInstalled().length === 0}>
                <p class="settings-description">{installed().length === 0 ? t("ui.676") : t("ui.677")}</p>
              </Show>
              <div class="settings-picker-list">
                <For each={filteredInstalled()}>
                  {(app) => (
                    <button class="settings-picker-item" onClick={() => add(app)}>
                      <span class="settings-picker-identity">
                        <Show when={appIconSrc(app.iconBase64)}>
                          {(icon) => <img class="settings-app-icon" src={icon()} alt="" />}
                        </Show>
                        <span class="settings-label">{app.name}</span>
                      </span>
                      <span class="settings-description">{app.bundleId}</span>
                    </button>
                  )}
                </For>
              </div>
            </div>
          </Group>
        </Show>
        <Group>
          <Show when={apps().length === 0}>
            <div class="settings-empty-inline">
              <span class="settings-label">{t("ui.230")}</span>
              <span class="settings-description">{t("ui.234")}</span>
            </div>
          </Show>
          <For each={apps()}>
            {(app, index) => (
              <Row
                label={displayOpenWithLabel(app)}
                icon={appIconSrc(app.iconBase64)}
                description={t("ui.174")}
                divider={index() < apps().length - 1}
              >
                <div class="settings-inline-group">
                  <Toggle
                    checked={app.isTopLevel}
                    label={t("ui.680")}
                    onChange={(checked) => toggleTopLevel(app, checked)}
                  />
                  <button class="btn" onClick={() => remove(app)}>
                    {t("settings.remove")}
                  </button>
                </div>
              </Row>
            )}
          </For>
        </Group>
      </div>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("ui.754")}</h3>
        <Show when={defaultError()}>{(msg) => <p class="error">{msg()}</p>}</Show>
        <Group>
          <For each={COMMON_DEFAULT_APP_EXTENSIONS}>
            {(extension) => {
              const row = () => defaultRows()[extension];
              return (
                <Row label={extension}>
                  <Show
                    when={!row()?.loading}
                    fallback={<span class="settings-description">{t("ui.223")}</span>}
                  >
                    <Select
                      class="settings-select settings-app-select"
                      size="compact"
                      value={currentDefault(extension)}
                      options={defaultOptions(extension)}
                      placeholder={t("ui.180")}
                      onChange={(value) => changeDefault(extension, value)}
                    />
                  </Show>
                </Row>
              );
            }}
          </For>
        </Group>
      </div>
    </div>
  );
}

/** 传输与集成：文件速递开关、LocalSend 设备名与接收位置。 */
function IntegrationsPage() {
  const [status, setStatus] = createSignal<LocalSendStatus>();
  const [alias, setAlias] = createSignal("");
  const [receiveDir, setReceiveDir] = createSignal("");
  const [deliveryEnabled, setDeliveryEnabled] = createSignal(true);
  const [aiAnalysis, setAiAnalysis] = createSignal(false);
  const [aiStats, setAiStats] = createSignal<PhotoAnalysisStats>();
  const [error, setError] = createSignal<string>();

  const applyStatus = (next: LocalSendStatus) => {
    setStatus(next);
    setAlias(next.alias ?? "");
    setReceiveDir(next.receiveDirectory ?? "");
  };

  createEffect(() => {
    localsendStatus()
      .then(applyStatus)
      .catch((err) => setError(errorText(err)));
    getSetting("file_delivery_enabled")
      .then((raw) => setDeliveryEnabled(parseBool(raw, true)))
      .catch(() => undefined);
    getSetting("ai_analysis_enabled")
      .then((raw) => setAiAnalysis(parseBool(raw, false)))
      .catch(() => undefined);
    photoAnalysisStats()
      .then(setAiStats)
      .catch(() => undefined);
  });

  const toggleAiAnalysis = (checked: boolean) => {
    setAiAnalysis(checked);
    setError(undefined);
    void setSetting("ai_analysis_enabled", checked ? "true" : "false")
      .then(() => photoAnalysisStats().then(setAiStats).catch(() => undefined))
      .catch((err) => setError(errorText(err)));
  };

  const analysisTime = () => {
    const value = aiStats()?.lastAnalyzedAtMs;
    return value ? new Date(value).toLocaleString() : t("settings.ai_analysis.stats.never");
  };

  const run = (action: () => Promise<LocalSendStatus>) => {
    setError(undefined);
    void action()
      .then(applyStatus)
      .catch((err) => setError(errorText(err)));
  };

  const pickReceiveDir = () => {
    chooseFolder()
      .then((path) => path && run(() => localsendSetReceiveDirectory(path)))
      .catch((err) => setError(errorText(err)));
  };

  return (
    <div class="settings-page">
      <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("settings.file_delivery")}</h3>
        <Group>
          <Row label={t("settings.file_delivery.title")} description={t("settings.file_delivery.description")}>
            <Toggle
              checked={deliveryEnabled()}
              label={t("settings.file_delivery.title")}
              onChange={(checked) => {
                setDeliveryEnabled(checked);
                void setSetting("file_delivery_enabled", checked ? "true" : "false").catch((err) =>
                  setError(errorText(err)),
                );
              }}
            />
          </Row>
        </Group>
      </div>
      <div class="settings-section">
        <h3 class="settings-section-title">LocalSend</h3>
        <Group>
          <Row label={t("ui.158")} divider>
            <Toggle
              checked={status()?.enabled ?? false}
              label={t("ui.158")}
              onChange={(checked) => run(() => localsendSetEnabled(checked))}
            />
          </Row>
          <Row label={t("ui.245")} divider>
            <input
              class="modal-input settings-inline-input"
              value={alias()}
              onInput={(e) => setAlias(e.currentTarget.value)}
              onBlur={() => run(() => localsendSetAlias(alias().trim()))}
              onKeyDown={(e) => e.key === "Enter" && run(() => localsendSetAlias(alias().trim()))}
            />
          </Row>
          <Row label={t("ui.182")} divider>
            <div class="settings-inline-group">
              <span class="settings-description settings-path">{receiveDir()}</span>
              <button class="btn" onClick={pickReceiveDir}>
                {t("ui.215")}
              </button>
            </div>
          </Row>
          <Row
            label={t("localsend.receive_direct")}
            description={
              status()?.running
                ? t("p2.localsend.receiving", status()?.listeningPort ?? 0)
                : t("p2.localsend.notRunning")
            }
          >
            <button
              class="btn"
              disabled={!status()?.enabled}
              onClick={() => run(() => (status()?.running ? localsendStop() : localsendStart()))}
            >
              {status()?.running ? t("p2.localsend.stopReceiving") : t("p2.localsend.startReceiving")}
            </button>
          </Row>
        </Group>
        <Show when={status()?.lastError}>
          {(message) => <p class="settings-description settings-note error">{message()}</p>}
        </Show>
      </div>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("settings.ai_analysis.section")}</h3>
        <Group>
          <Row label={t("settings.ai_analysis")} description={t("settings.ai_analysis.description")}>
            <Toggle
              checked={aiAnalysis()}
              label={t("settings.ai_analysis")}
              onChange={toggleAiAnalysis}
            />
          </Row>
        </Group>
        <Group>
          <Row compact label={t("settings.ai_analysis.stats.analyzed")}>
            <span class="settings-description">{aiStats()?.analyzedCount ?? 0}</span>
          </Row>
          <Row compact label={t("settings.ai_analysis.stats.tagged")}>
            <span class="settings-description">{aiStats()?.taggedCount ?? 0}</span>
          </Row>
          <Row compact label={t("settings.ai_analysis.stats.ocr")}>
            <span class="settings-description">{aiStats()?.ocrCount ?? 0}</span>
          </Row>
          <Row compact label={t("settings.ai_analysis.stats.faces")}>
            <span class="settings-description">{aiStats()?.faceCount ?? 0}</span>
          </Row>
          <Row compact label={t("settings.ai_analysis.stats.failed")}>
            <span class="settings-description">{aiStats()?.failedCount ?? 0}</span>
          </Row>
          <Row compact label={t("settings.ai_analysis.stats.last")}>
            <span class="settings-description">{analysisTime()}</span>
          </Row>
        </Group>
      </div>
    </div>
  );
}

const SHORTCUT_LABEL_KEYS: Record<string, string> = {
  "view.toggleHidden": "shortcut.view.toggleHidden",
};

function shortcutLabel(item: Shortcut): string {
  const key = SHORTCUT_LABEL_KEYS[item.id];
  return key ? t(key) : item.label;
}

function ShortcutsPage(props: { onShortcutsChange?: (list: Shortcut[]) => void }) {
  const [shortcuts, setShortcuts] = createSignal<Shortcut[]>([]);
  const [drafts, setDrafts] = createSignal<Record<string, string>>({});
  const [errors, setErrors] = createSignal<Record<string, string>>({});
  const [recording, setRecording] = createSignal<string | null>(null);
  const [hints, setHints] = createSignal(true);
  const [error, setError] = createSignal<string>();

  createEffect(() => {
    listShortcuts()
      .then(setShortcuts)
      .catch((err) => setError(errorText(err)));
    getSetting("shortcut_hints_enabled")
      .then((raw) => setHints(parseBool(raw, true)))
      .catch(() => undefined);
  });

  const groups = createMemo(() => {
    const map = new Map<string, Shortcut[]>();
    for (const item of shortcuts()) {
      const list = map.get(item.group) ?? [];
      list.push(item);
      map.set(item.group, list);
    }
    return [...map.entries()].map(([group, items]) => ({ group, items }));
  });

  const apply = (list: Shortcut[]) => {
    setShortcuts(list);
    setDrafts({});
    setErrors({});
    setRecording(null);
    setError(undefined);
    props.onShortcutsChange?.(list);
  };

  const save = (id: string) => {
    const binding = drafts()[id];
    if (!binding) return;
    setShortcut(id, binding)
      .then(apply)
      .catch((err) => setErrors((prev) => ({ ...prev, [id]: errorText(err) })));
  };

  const capture = (item: Shortcut, event: KeyboardEvent) => {
    if (recording() !== item.id) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") {
      setRecording(null);
      return;
    }
    const next = bindingFromKeyEvent(event);
    if (!next) return;
    setRecording(null);
    setDrafts((prev) => ({ ...prev, [item.id]: next }));
    setErrors((prev) => {
      if (!(item.id in prev)) return prev;
      const rest = { ...prev };
      delete rest[item.id];
      return rest;
    });
  };

  return (
    <div class="settings-page">
      <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
      <Group>
        <Row label={t("ui.runtime.280")} description={t("ui.runtime.073")}>
          <Toggle
            checked={hints()}
            label={t("ui.runtime.280")}
            onChange={(checked) => {
              setHints(checked);
              void setSetting("shortcut_hints_enabled", checked ? "true" : "false").catch((err) =>
                setError(errorText(err)),
              );
            }}
          />
        </Row>
      </Group>
      <For each={groups()}>
        {(group) => (
          <div class="settings-section">
            <h3 class="settings-section-title">{group.group}</h3>
            <Group>
              <For each={group.items}>
                {(item, index) => {
                  const draft = () => drafts()[item.id];
                  const display = () => {
                    if (recording() === item.id) return t("ui.runtime.150");
                    return formatBindingDisplay(draft() ?? item.binding);
                  };
                  return (
                    <div class={`settings-shortcut-row${index() < group.items.length - 1 ? " settings-divider" : ""}`}>
                      <div class="settings-row-text">
                        <span class="settings-label">{shortcutLabel(item)}</span>
                        <Show when={errors()[item.id]}>
                          {(message) => <span class="settings-description error">{message()}</span>}
                        </Show>
                      </div>
                      <div class="settings-row-control settings-shortcut-keys">
                        <Show
                          when={item.editable}
                          fallback={
                            <span class="settings-binding-fixed" title={t("ui.runtime.212")}>
                              {formatBindingDisplay(item.binding)}
                            </span>
                          }
                        >
                          <button
                            type="button"
                            class="settings-binding-control"
                            classList={{ recording: recording() === item.id }}
                            aria-label={t("ui.runtime.025", shortcutLabel(item))}
                            title={recording() === item.id ? t("ui.runtime.011") : undefined}
                            onClick={(event) => {
                              event.currentTarget.focus();
                              setRecording(item.id);
                            }}
                            onKeyDown={(event) => capture(item, event)}
                            onBlur={() => {
                              if (recording() === item.id) setRecording(null);
                            }}
                          >
                            {display()}
                          </button>
                          <button
                            class="btn"
                            classList={{ "btn-primary": Boolean(draft()) }}
                            disabled={!draft()}
                            onClick={() => save(item.id)}
                          >
                            {t("settings.save")}
                          </button>
                          <button
                            class="btn"
                            disabled={item.binding === item.defaultBinding}
                            onClick={() =>
                              resetShortcut(item.id)
                                .then(apply)
                                .catch((err) => setError(errorText(err)))
                            }
                          >
                            {t("ui.runtime.135")}
                          </button>
                        </Show>
                      </div>
                    </div>
                  );
                }}
              </For>
            </Group>
          </div>
        )}
      </For>
      <button
        class="btn settings-align-end"
        onClick={() => resetAllShortcuts().then(apply).catch((err) => setError(errorText(err)))}
      >
        {t("p2.shortcuts.resetAll")}
      </button>
    </div>
  );
}

function AboutPage() {
  const [info, setInfo] = createSignal<DiagnosticsInfo>();
  const [error, setError] = createSignal<string>();
  const [migration, setMigration] = createSignal<MigrationStatus>();
  const [migrationNotice, setMigrationNotice] = createSignal<string>();
  const [report, setReport] = createSignal("");
  const [reportNotice, setReportNotice] = createSignal<string>();
  const [redact, setRedact] = createSignal(true);
  const [includeLogs, setIncludeLogs] = createSignal(true);

  const buildReport = () => {
    const data = info();
    const lines = [
      "## 环境",
      data ? `- 应用版本：${data.appVersion}` : "",
      data ? `- 系统：${data.os} / ${data.arch}` : "",
      data ? `- 设置数据库：${redact() ? "~/Library/Application Support/Finder-Rust/index.db" : data.dbPath}` : "",
      data ? `- 搜索数据库：${redact() ? "~/Library/Application Support/Finder-Rust/search.db" : data.searchDbPath}` : "",
      data ? `- 标签数据库：${redact() ? "~/Library/Application Support/Finder-Rust/tags.db" : data.tagsDbPath}` : "",
      "",
      "## 问题描述",
      t("about.report.description_placeholder"),
    ];
    if (includeLogs()) lines.push("", t("about.report.no_logs"));
    return lines.filter((line, index, arr) => line !== "" || (index > 0 && arr[index - 1] !== "")).join("\n");
  };

  const refreshReport = () => setReport(buildReport());

  const runUpdate = async (action: () => Promise<void>) => {
    setError(undefined);
    try {
      await action();
    } catch (err) {
      setError(errorText(err));
    }
  };
  const openExternal = (url: string) => {
    setError(undefined);
    openUrl(url).catch(() => setError(t("settings.review.open_failed")));
  };

  createEffect(() => {
    diagnosticsInfo()
      .then((data) => {
        setInfo(data);
        setReport(buildReport());
      })
      .catch((err) => setError(errorText(err)));
    migrationStatus()
      .then(setMigration)
      .catch(() => undefined);
  });

  createEffect(() => {
    redact();
    includeLogs();
    info();
    refreshReport();
  });

  const copyReport = () => {
    navigator.clipboard
      .writeText(report())
      .then(() => setReportNotice(t("settings.feedback.copied")))
      .catch((err) => setError(errorText(err)));
  };

  const saveReport = () => {
    const blob = new Blob([report()], { type: "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = "finder-rust-feedback.txt";
    anchor.click();
    URL.revokeObjectURL(url);
    setReportNotice(t("settings.feedback.saved"));
  };

  const submitFeedback = () => {
    const body = encodeURIComponent(report());
    openExternal(`https://github.com/LevantLaw/Finder-Rust/issues/new?body=${body}`);
  };

  return (
    <div class="settings-page">
      <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
      <div class="settings-about-card">
        <img class="settings-about-icon" src={logoUrl} alt="" />
        <div class="settings-row-text">
          <span class="settings-about-name">Finder-Rust</span>
          <span class="settings-description">{t("ui.138")}</span>
          <Show when={info()}>
            {(data) => <span class="settings-description">{t("ui.690", data().appVersion, "")}</span>}
          </Show>
          <button
            class="btn settings-align-start"
            onClick={() => openExternal("https://github.com/LevantLaw/Finder-Rust")}
          >
            {t("settings.review.github")}
          </button>
        </div>
      </div>
      <div class="settings-section">
        <h3 class="settings-section-title">{t("settings.feedback.title")}</h3>
        <Group>
          <div class="settings-feedback">
            <div class="settings-feedback-options">
              <label class="modal-check">
                <input type="checkbox" checked={redact()} onChange={(e) => setRedact(e.currentTarget.checked)} />
                {t("settings.feedback.redact_names")}
              </label>
              <label class="modal-check">
                <input type="checkbox" checked={includeLogs()} onChange={(e) => setIncludeLogs(e.currentTarget.checked)} />
                {t("settings.feedback.include_logs")}
              </label>
              <button class="btn" onClick={refreshReport}>
                {t("settings.feedback.refresh")}
              </button>
            </div>
            <textarea class="settings-report-preview" readOnly value={report()} aria-label={t("settings.feedback.preview_label")} />
            <p class="settings-description">{t("settings.feedback.redact_hint")}</p>
            <Show when={reportNotice()}>{(msg) => <p class="settings-description settings-note">{msg()}</p>}</Show>
            <div class="settings-feedback-actions">
              <button class="btn" onClick={copyReport}>
                {t("settings.feedback.copy")}
              </button>
              <button class="btn" onClick={saveReport}>
                {t("settings.feedback.save_file")}
              </button>
              <button class="btn btn-primary" onClick={submitFeedback}>
                {t("settings.feedback.github_submit")}
              </button>
            </div>
          </div>
        </Group>
      </div>
      <Show when={migration()}>
        {(data) => (
          <Show when={data().needsMigration || data().migrated || data().rolledBack}>
            <div class="settings-section">
              <h3 class="settings-section-title">{t("p2.migration.title")}</h3>
              <Group>
                <Row
                  label={
                    data().migrated
                      ? t("p2.migration.migrated")
                      : data().rolledBack
                        ? t("p2.migration.rolledBack")
                        : t("p2.migration.detected")
                  }
                  description={
                    data().migratedKeys.length > 0
                      ? t("p2.migration.keys", data().migratedKeys.join("、"))
                      : data().backupPath
                        ? t("p2.migration.backup", data().backupPath!)
                        : migrationNotice()
                  }
                >
                  <Show when={!data().migrated}>
                    <button
                      class="btn"
                      onClick={() =>
                        void runUpdate(async () => {
                          setMigrationNotice(undefined);
                          setMigration(await migrateData());
                          setMigrationNotice(t("p2.migration.migratedNotice"));
                        })
                      }
                    >
                      {t("p2.migration.run")}
                    </button>
                  </Show>
                  <Show when={data().migrated}>
                    <button
                      class="btn"
                      onClick={() =>
                        void runUpdate(async () => {
                          setMigrationNotice(undefined);
                          setMigration(await rollbackMigration());
                          setMigrationNotice(t("p2.migration.rolledBackNotice"));
                        })
                      }
                    >
                      {t("p2.migration.rollback")}
                    </button>
                  </Show>
                </Row>
              </Group>
            </div>
          </Show>
        )}
      </Show>
      <Show when={info()}>
        {(data) => (
          <dl class="info-fields settings-diagnostics">
            <div class="info-field">
              <dt>{t("p2.about.version")}</dt>
              <dd>{data().appVersion}</dd>
            </div>
            <div class="info-field">
              <dt>{t("settings.system")}</dt>
              <dd>
                {data().os} / {data().arch}
              </dd>
            </div>
            <div class="info-field">
              <dt>{t("p2.about.settingsDb")}</dt>
              <dd>{data().dbPath}</dd>
            </div>
            <div class="info-field">
              <dt>{t("p2.about.searchDb")}</dt>
              <dd>{data().searchDbPath}</dd>
            </div>
            <div class="info-field">
              <dt>{t("p2.about.tagsDb")}</dt>
              <dd>{data().tagsDbPath}</dd>
            </div>
          </dl>
        )}
      </Show>
    </div>
  );
}
