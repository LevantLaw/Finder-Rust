import { createSignal, For, Match, Show, Switch, type JSX } from "solid-js";
import { t } from "../../i18n";
import type {
  MountInfo,
  NetworkLocation,
  NetworkServer,
  SftpConnectionRequest,
  SftpEntry,
} from "../../lib/ipc";
import {
  errorText,
  networkDeleteLocation,
  networkDiscover,
  networkListLocations,
  networkListMounts,
  networkMount,
  networkSaveLocation,
  networkUnmount,
  sftpHostFingerprint,
  sftpList,
  sftpRead,
  sftpWrite,
} from "../../lib/ipc";

type Props = {
  open: boolean;
  onClose: () => void;
  onOpenDirectory: (path: string) => void;
};

type Tab = "discover" | "mount" | "locations" | "sftp";

const SERVICE_LABEL: Record<string, string> = { sftp: "SFTP", smb: "SMB", webDav: "WebDAV" };

const TABS: { key: Tab; labelKey: string; hintKey: string }[] = [
  { key: "discover", labelKey: "p2.network.discover", hintKey: "p2.network.hintDiscover" },
  { key: "mount", labelKey: "p2.network.mount", hintKey: "p2.network.hintMount" },
  { key: "locations", labelKey: "p2.network.locations", hintKey: "p2.network.hintLocations" },
  { key: "sftp", labelKey: "p2.network.sftp", hintKey: "p2.network.hintSftp" },
];

function parentPath(path: string): string {
  const trimmed = path.replace(/\/+$/, "");
  const idx = trimmed.lastIndexOf("/");
  return idx <= 0 ? "/" : trimmed.slice(0, idx);
}

function Row(props: { label: string; description?: string; children: JSX.Element }) {
  return (
    <div class="settings-row">
      <div class="settings-row-text">
        <span class="settings-label">{props.label}</span>
        <Show when={props.description}>
          <span class="settings-description">{props.description}</span>
        </Show>
      </div>
      <div class="settings-row-control">{props.children}</div>
    </div>
  );
}

function Group(props: { children: JSX.Element }) {
  return <div class="settings-group">{props.children}</div>;
}

function TabIcon(props: { tab: Tab }) {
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
        <Match when={props.tab === "discover"}>
          <path d="M5 12.55a11 11 0 0 1 14.08 0" />
          <path d="M1.42 9a16 16 0 0 1 21.16 0" />
          <path d="M8.53 16.11a6 6 0 0 1 6.95 0" />
          <path d="M12 20h.01" />
        </Match>
        <Match when={props.tab === "mount"}>
          <path d="M12 22v-5" />
          <path d="M9 8V2M15 8V2" />
          <path d="M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z" />
        </Match>
        <Match when={props.tab === "locations"}>
          <path d="M20 10c0 6-8 12-8 12s-8-6-8-12a8 8 0 0 1 16 0Z" />
          <circle cx="12" cy="10" r="3" />
        </Match>
        <Match when={props.tab === "sftp"}>
          <rect x="2" y="4" width="20" height="16" rx="2" />
          <path d="m6 9 3 3-3 3M13 15h5" />
        </Match>
      </Switch>
    </svg>
  );
}

/** 网络面板：局域网发现、SMB/WebDAV 系统挂载、网络位置与 SFTP 浏览/编辑回传。 */
export function NetworkView(props: Props) {
  const [tab, setTab] = createSignal<Tab>("discover");
  const [error, setError] = createSignal<string>();
  const [notice, setNotice] = createSignal<string>();
  const [servers, setServers] = createSignal<NetworkServer[]>([]);
  const [mounts, setMounts] = createSignal<MountInfo[]>([]);
  const [locations, setLocations] = createSignal<NetworkLocation[]>([]);
  const [address, setAddress] = createSignal("");
  const [locationName, setLocationName] = createSignal("");

  const [host, setHost] = createSignal("");
  const [port, setPort] = createSignal("22");
  const [username, setUsername] = createSignal("");
  const [password, setPassword] = createSignal("");
  const [keyPath, setKeyPath] = createSignal("");
  const [passphrase, setPassphrase] = createSignal("");
  const [fingerprint, setFingerprint] = createSignal("");
  const [sftpRequest, setSftpRequest] = createSignal<SftpConnectionRequest>();
  const [entries, setEntries] = createSignal<SftpEntry[]>([]);
  const [cwd, setCwd] = createSignal(".");
  const [editing, setEditing] = createSignal<{ path: string; text: string }>();

  const currentTab = () => TABS.find((item) => item.key === tab()) ?? TABS[0]!;

  const run = async (action: () => Promise<void>) => {
    setError(undefined);
    try {
      await action();
    } catch (err) {
      setError(errorText(err));
    }
  };

  const loadMounts = async () => setMounts(await networkListMounts());
  const loadLocations = async () => setLocations(await networkListLocations());

  const refreshAll = () =>
    run(async () => {
      await Promise.all([loadMounts(), loadLocations()]);
    });

  const baseRequest = (): SftpConnectionRequest => ({
    host: host().trim(),
    port: Number(port()) || 22,
    username: username().trim(),
    password: password() || null,
    privateKeyPath: keyPath().trim() || null,
    keyPassphrase: passphrase() || null,
    hostKeyFingerprint: null,
  });

  const fetchFingerprint = () =>
    run(async () => {
      setNotice(undefined);
      const value = await sftpHostFingerprint(baseRequest());
      setFingerprint(value);
      setNotice(t("p2.network.fingerprintNotice", value));
    });

  const connectSftp = (path = ".") =>
    run(async () => {
      const trusted = fingerprint().trim();
      if (!trusted) {
        setError(t("p2.network.needFingerprint"));
        return;
      }
      const request = { ...baseRequest(), hostKeyFingerprint: trusted };
      const list = await sftpList(request, path);
      setSftpRequest(request);
      setCwd(path);
      setEntries(list);
      setEditing(undefined);
      setNotice(t("p2.network.connected", request.username, request.host, path));
    });

  const openSftpEntry = (entry: SftpEntry) =>
    run(async () => {
      if (entry.isDir) {
        await connectSftp(entry.path);
        return;
      }
      const request = sftpRequest();
      if (!request) return;
      const bytes = await sftpRead(request, entry.path);
      setEditing({ path: entry.path, text: new TextDecoder().decode(bytes) });
    });

  const saveRemoteFile = () =>
    run(async () => {
      const request = sftpRequest();
      const file = editing();
      if (!request || !file) return;
      await sftpWrite(request, file.path, new TextEncoder().encode(file.text));
      setNotice(t("p2.network.pushedBack", file.path));
    });

  const mountAddress = (input: string) =>
    run(async () => {
      const info = await networkMount(input);
      await loadMounts();
      setNotice(t("p2.network.mounted", info.mountPoint));
    });

  const openServer = (server: NetworkServer) => {
    if (server.service === "sftp") {
      setHost(server.host);
      setPort(String(server.port));
      setFingerprint("");
      setSftpRequest(undefined);
      setEntries([]);
      setTab("sftp");
    } else {
      const scheme = server.service === "smb" ? "smb" : "webdav";
      setAddress(`${scheme}://${server.host}:${server.port}/`);
      setTab("mount");
    }
  };

  const openLocation = (location: NetworkLocation) => {
    if (location.input.startsWith("smb://") || location.input.startsWith("webdav") || location.input.startsWith("//")) {
      setAddress(location.input);
      setTab("mount");
      return;
    }
    // sftp://user@host:port
    const rest = location.input.replace(/^sftp:\/\//, "");
    const [authority] = rest.split("/");
    const [creds, hostPort] = (authority ?? "").split("@").length > 1 ? (authority ?? "").split("@") : ["", authority ?? ""];
    const [h, p] = (hostPort ?? "").split(":");
    setUsername((creds ?? "").split(":")[0] ?? "");
    setHost(h ?? "");
    if (p) setPort(p);
    setFingerprint("");
    setSftpRequest(undefined);
    setEntries([]);
    setTab("sftp");
  };

  return (
    <Show when={props.open}>
      <div class="modal-backdrop" onClick={(e) => e.target === e.currentTarget && props.onClose()}>
        <div
          class="settings-window network-window"
          role="dialog"
          aria-modal="true"
          aria-label={t("network.title")}
          tabIndex={-1}
          onKeyDown={(e) => e.key === "Escape" && props.onClose()}
        >
          <header class="settings-header">
            <div class="settings-header-title">
              <span class="settings-header-mark" aria-hidden="true">ME</span>
              <span>{t("network.title")}</span>
            </div>
            <button
              type="button"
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
            <nav class="settings-nav" aria-label={t("network.title")}>
              <For each={TABS}>
                {(item) => (
                  <button
                    type="button"
                    class={tab() === item.key ? "settings-nav-item active" : "settings-nav-item"}
                    aria-current={tab() === item.key ? "page" : undefined}
                    onClick={() => setTab(item.key)}
                  >
                    <TabIcon tab={item.key} />
                    <span>{t(item.labelKey)}</span>
                  </button>
                )}
              </For>
            </nav>
            <section class="settings-content">
              <div class="settings-page-head">
                <h2 class="settings-page-title">{t(currentTab().labelKey)}</h2>
                <p class="preview-hint">{t(currentTab().hintKey)}</p>
              </div>
              <div class="settings-page">
                <Show when={error()}>
                  {(msg) => (
                    <p class="settings-note network-note-error" role="alert">
                      {msg()}
                    </p>
                  )}
                </Show>
                <Show when={notice()}>
                  {(msg) => (
                    <p class="settings-note" role="status">
                      {msg()}
                    </p>
                  )}
                </Show>

                <Show when={tab() === "discover"}>
                  <div class="settings-section">
                    <div class="settings-section-head">
                      <h3 class="settings-section-title">{t("p2.network.discover")}</h3>
                      <div class="settings-inline-group">
                        <button
                          type="button"
                          class="btn btn-primary"
                          onClick={() =>
                            run(async () => {
                              setNotice(t("p2.network.searching"));
                              const found = await networkDiscover(2000);
                              setServers(found);
                              setNotice(found.length ? t("p2.network.found", found.length) : t("p2.network.none"));
                            })
                          }
                        >
                          {t("p2.network.search")}
                        </button>
                        <button type="button" class="btn" onClick={() => void refreshAll()}>
                          {t("network.refresh")}
                        </button>
                      </div>
                    </div>
                    <Show
                      when={servers().length > 0}
                      fallback={
                        <Group>
                          <div class="settings-empty-inline">
                            <span class="settings-label">{t("p2.network.none")}</span>
                            <span class="settings-description">{t("network.empty")}</span>
                          </div>
                        </Group>
                      }
                    >
                      <Group>
                        <For each={servers()}>
                          {(server) => (
                            <Row
                              label={server.name}
                              description={`${server.host}:${server.port}`}
                            >
                              <span class="network-badge">{SERVICE_LABEL[server.service] ?? server.service}</span>
                              <button type="button" class="btn" onClick={() => openServer(server)}>
                                {server.service === "sftp" ? t("network.connect-short") : t("p2.network.goMount")}
                              </button>
                            </Row>
                          )}
                        </For>
                      </Group>
                    </Show>
                  </div>
                </Show>

                <Show when={tab() === "mount"}>
                  <div class="settings-section">
                    <h3 class="settings-section-title">{t("p2.network.mount")}</h3>
                    <Group>
                      <Row label={t("network.column.address")} description={t("p2.network.mountPlaceholder")}>
                        <input
                          class="modal-input settings-inline-input network-field"
                          placeholder={t("p2.network.mountPlaceholder")}
                          value={address()}
                          onInput={(e) => setAddress(e.currentTarget.value)}
                          onKeyDown={(e) => e.key === "Enter" && void mountAddress(address())}
                        />
                        <button type="button" class="btn btn-primary" onClick={() => void mountAddress(address())}>
                          {t("p2.network.mount")}
                        </button>
                      </Row>
                      <Row label={t("p2.network.saveLocation")} description={t("p2.network.locationName")}>
                        <input
                          class="modal-input settings-inline-input network-field"
                          placeholder={t("p2.network.locationName")}
                          value={locationName()}
                          onInput={(e) => setLocationName(e.currentTarget.value)}
                        />
                        <button
                          type="button"
                          class="btn"
                          onClick={() =>
                            run(async () => {
                              await networkSaveLocation({
                                id: `${Date.now()}`,
                                name: locationName().trim() || address(),
                                input: address().trim(),
                              });
                              await loadLocations();
                              setNotice(t("p2.network.locationSaved"));
                            })
                          }
                        >
                          {t("p2.network.saveLocation")}
                        </button>
                      </Row>
                    </Group>
                  </div>
                  <div class="settings-section">
                    <div class="settings-section-head">
                      <h3 class="settings-section-title">{t("p2.network.currentMounts")}</h3>
                      <button type="button" class="btn" onClick={() => void refreshAll()}>
                        {t("network.refresh")}
                      </button>
                    </div>
                    <Show
                      when={mounts().length > 0}
                      fallback={
                        <Group>
                          <div class="settings-empty-inline">
                            <span class="settings-label">{t("p2.network.currentMounts")}</span>
                            <span class="settings-description">{t("p2.network.noMounts")}</span>
                          </div>
                        </Group>
                      }
                    >
                      <Group>
                        <For each={mounts()}>
                          {(mount) => (
                            <Row label={mount.mountPoint} description={mount.remote}>
                              <span class="network-badge">{SERVICE_LABEL[mount.service] ?? mount.service}</span>
                              <button type="button" class="btn" onClick={() => props.onOpenDirectory(mount.mountPoint)}>
                                {t("network.open")}
                              </button>
                              <button
                                type="button"
                                class="btn btn-danger"
                                onClick={() =>
                                  run(async () => {
                                    await networkUnmount(mount.mountPoint);
                                    await loadMounts();
                                    setNotice(t("p2.network.unmounted", mount.mountPoint));
                                  })
                                }
                              >
                                {t("p2.network.unmount")}
                              </button>
                            </Row>
                          )}
                        </For>
                      </Group>
                    </Show>
                  </div>
                </Show>

                <Show when={tab() === "locations"}>
                  <div class="settings-section">
                    <div class="settings-section-head">
                      <h3 class="settings-section-title">{t("p2.network.locations")}</h3>
                      <button type="button" class="btn" onClick={() => void refreshAll()}>
                        {t("network.refresh")}
                      </button>
                    </div>
                    <Show
                      when={locations().length > 0}
                      fallback={
                        <Group>
                          <div class="settings-empty-inline">
                            <span class="settings-label">{t("p2.network.locations")}</span>
                            <span class="settings-description">{t("p2.network.noLocations")}</span>
                          </div>
                        </Group>
                      }
                    >
                      <Group>
                        <For each={locations()}>
                          {(location) => (
                            <Row label={location.name} description={location.input}>
                              <button type="button" class="btn" onClick={() => openLocation(location)}>
                                {t("p2.network.use")}
                              </button>
                              <button
                                type="button"
                                class="btn btn-danger"
                                onClick={() =>
                                  run(async () => {
                                    setLocations(await networkDeleteLocation(location.id));
                                  })
                                }
                              >
                                {t("tasks.action.delete")}
                              </button>
                            </Row>
                          )}
                        </For>
                      </Group>
                    </Show>
                  </div>
                </Show>

                <Show when={tab() === "sftp"}>
                  <div class="settings-section">
                    <h3 class="settings-section-title">{t("p2.network.sftp")}</h3>
                    <Group>
                      <Row label={t("p2.network.host")}>
                        <input
                          class="modal-input settings-inline-input network-field"
                          placeholder={t("p2.network.host")}
                          value={host()}
                          onInput={(e) => setHost(e.currentTarget.value)}
                        />
                      </Row>
                      <Row label={t("ui.497")}>
                        <input
                          class="modal-input settings-inline-input network-field network-field-narrow"
                          placeholder={t("ui.497")}
                          value={port()}
                          onInput={(e) => setPort(e.currentTarget.value)}
                        />
                      </Row>
                      <Row label={t("ui.518")}>
                        <input
                          class="modal-input settings-inline-input network-field"
                          placeholder={t("ui.518")}
                          value={username()}
                          onInput={(e) => setUsername(e.currentTarget.value)}
                        />
                      </Row>
                      <Row label={t("ui.510")}>
                        <input
                          class="modal-input settings-inline-input network-field"
                          type="password"
                          placeholder={t("ui.510")}
                          value={password()}
                          onInput={(e) => setPassword(e.currentTarget.value)}
                        />
                      </Row>
                      <Row label={t("p2.network.keyPath")}>
                        <input
                          class="modal-input settings-inline-input network-field"
                          placeholder={t("p2.network.keyPath")}
                          value={keyPath()}
                          onInput={(e) => setKeyPath(e.currentTarget.value)}
                        />
                      </Row>
                      <Row label={t("p2.network.passphrase")}>
                        <input
                          class="modal-input settings-inline-input network-field"
                          type="password"
                          placeholder={t("p2.network.passphrase")}
                          value={passphrase()}
                          onInput={(e) => setPassphrase(e.currentTarget.value)}
                        />
                      </Row>
                      <Row label={t("p2.network.getFingerprint")}>
                        <button type="button" class="btn" onClick={() => void fetchFingerprint()}>
                          {t("p2.network.getFingerprint")}
                        </button>
                      </Row>
                      <Row label={t("p2.network.trustedFingerprint")}>
                        <input
                          class="modal-input settings-inline-input network-field"
                          placeholder={t("p2.network.trustedFingerprint")}
                          value={fingerprint()}
                          onInput={(e) => setFingerprint(e.currentTarget.value)}
                        />
                        <button type="button" class="btn btn-primary" onClick={() => void connectSftp(".")}>
                          {t("p2.network.trustConnect")}
                        </button>
                      </Row>
                    </Group>
                  </div>
                  <Show when={sftpRequest()}>
                    <div class="settings-section">
                      <div class="settings-section-head">
                        <h3 class="settings-section-title">{t("network.column.name")}</h3>
                        <div class="settings-inline-group">
                          <span class="settings-description settings-path">{cwd()}</span>
                          <button type="button" class="btn" onClick={() => void connectSftp(parentPath(cwd()))}>
                            {t("p2.network.parentDir")}
                          </button>
                        </div>
                      </div>
                      <div class="sftp-columns">
                        <div class="sftp-list">
                          <For
                            each={entries()}
                            fallback={
                              <div class="settings-empty-inline">
                                <span class="settings-description">{t("p2.network.emptyDir")}</span>
                              </div>
                            }
                          >
                            {(entry) => (
                              <button type="button" class="sftp-entry" onClick={() => void openSftpEntry(entry)}>
                                <span class="sftp-entry-name">{entry.isDir ? "📁" : "📄"} {entry.name}</span>
                                <span class="sftp-entry-meta">{entry.isDir ? "" : `${entry.size} B`}</span>
                              </button>
                            )}
                          </For>
                        </div>
                        <Show when={editing()}>
                          {(file) => (
                            <div class="sftp-editor">
                              <div class="sftp-editor-head">
                                <span class="settings-description settings-path">{file().path}</span>
                                <button type="button" class="btn btn-primary" onClick={() => void saveRemoteFile()}>
                                  {t("p2.network.savePushBack")}
                                </button>
                              </div>
                              <textarea
                                class="sftp-text"
                                aria-label={file().path}
                                value={file().text}
                                onInput={(e) => setEditing({ path: file().path, text: e.currentTarget.value })}
                              />
                            </div>
                          )}
                        </Show>
                      </div>
                    </div>
                  </Show>
                </Show>
              </div>
            </section>
          </div>
        </div>
      </div>
    </Show>
  );
}
