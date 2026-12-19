import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { t } from "../../i18n";
import { Modal } from "../../components/dialogs/Modal";
import type { FileDeliveryEntry, LocalSendDevice, LocalSendIncomingRequest, LocalSendStatus } from "../../lib/ipc";
import {
  airdropSend,
  chooseFolder,
  deliveryMenuBarRunning,
  deliveryMenuBarStart,
  deliveryMenuBarStop,
  airdropSupported,
  deliveryAddStaging,
  deliveryClearStaging,
  deliveryListStaging,
  deliveryRemoveStaging,
  errorText,
  localsendConnect,
  localsendPendingIncoming,
  localsendRespondIncoming,
  localsendSend,
  localsendSetAlias,
  localsendSetEnabled,
  localsendSetReceiveDirectory,
  localsendStart,
  localsendStatus,
  localsendStop,
} from "../../lib/ipc";

type Props = {
  open: boolean;
  currentPath: string;
  onClose: () => void;
  onOpenDirectory: (path: string) => void;
};

/** 速递面板：暂存区、LocalSend 收发、AirDrop 与菜单栏入口。 */
export function DeliveryView(props: Props) {
  const [tab, setTab] = createSignal<"staging" | "localsend">("staging");
  const [entries, setEntries] = createSignal<FileDeliveryEntry[]>([]);
  const [status, setStatus] = createSignal<LocalSendStatus>();
  const [alias, setAlias] = createSignal("");
  const [receiveDir, setReceiveDir] = createSignal("");
  const [address, setAddress] = createSignal("");
  const [port, setPort] = createSignal("53317");
  const [device, setDevice] = createSignal<LocalSendDevice>();
  const [sendPaths, setSendPaths] = createSignal("");
  const [error, setError] = createSignal<string>();
  const [notice, setNotice] = createSignal<string>();
  const [airdropOk, setAirdropOk] = createSignal(false);
  const [menuBar, setMenuBar] = createSignal(false);
  const [pinOpen, setPinOpen] = createSignal(false);
  const [pinValue, setPinValue] = createSignal("");
  const [pinError, setPinError] = createSignal<string>();
  const [incoming, setIncoming] = createSignal<LocalSendIncomingRequest>();
  const [incomingDir, setIncomingDir] = createSignal("");
  let incomingTimer: number | undefined;
  let incomingBusy = false;

  const run = async (action: () => Promise<void>) => {
    setError(undefined);
    try {
      await action();
    } catch (err) {
      setError(errorText(err));
    }
  };

  const formatSize = (bytes: number): string => {
    if (bytes < 1024) return `${bytes} B`;
    const units = ["KB", "MB", "GB", "TB"];
    let value = bytes;
    let index = -1;
    do {
      value /= 1024;
      index += 1;
    } while (value >= 1024 && index < units.length - 1);
    return `${Number(value.toFixed(1))} ${units[index]}`;
  };

  const pollIncoming = async () => {
    if (incomingBusy || incoming()) return;
    incomingBusy = true;
    try {
      const request = await localsendPendingIncoming();
      if (request) {
        setIncomingDir(request.defaultDirectory);
        setIncoming(request);
      }
    } catch {
      // 轮询期间忽略瞬时错误
    } finally {
      incomingBusy = false;
    }
  };

  const respondIncoming = async (accepted: boolean) => {
    const request = incoming();
    if (!request) return;
    setIncoming(undefined);
    await run(async () => {
      await localsendRespondIncoming(request.id, accepted, accepted ? incomingDir() : undefined);
      if (accepted) setNotice(t("p2.localsend.received", request.files.length, incomingDir()));
    });
  };

  const sendToDevice = async (target: LocalSendDevice, paths: string[], pin?: string) => {
    setError(undefined);
    setPinError(undefined);
    try {
      const result = await localsendSend(target, paths, pin);
      setPinOpen(false);
      setNotice(
        result.skipped.length
          ? t("p2.localsend.sentSkipped", result.sent, result.skipped.length)
          : t("p2.localsend.sent", result.sent),
      );
    } catch (err) {
      const message = errorText(err);
      if (message.includes("PIN 码")) {
        setPinOpen(true);
      } else if (message.includes("PIN")) {
        setPinError(message);
        setPinOpen(true);
      } else {
        setError(message);
      }
    }
  };

  onMount(() => {
    void run(async () => {
      setEntries(await deliveryListStaging());
      const s = await localsendStatus();
      setStatus(s);
      setAlias(s.alias);
      setReceiveDir(s.receiveDirectory);
      setAirdropOk(await airdropSupported());
      setMenuBar(await deliveryMenuBarRunning());
    });
    incomingTimer = window.setInterval(() => void pollIncoming(), 1000);
  });

  onCleanup(() => {
    if (incomingTimer) clearInterval(incomingTimer);
  });

  const refreshStatus = async () => {
    const s = await localsendStatus();
    setStatus(s);
    return s;
  };

  return (
    <Show when={props.open}>
      <div class="modal-backdrop" onClick={(e) => e.target === e.currentTarget && props.onClose()}>
        <div class="network-workspace" role="dialog" aria-modal="true" aria-label={t("ui.552")}>
          <header class="panel-header">
            <strong class="panel-title">{t("ui.552")}</strong>
            <button class="btn" classList={{ active: tab() === "staging" }} onClick={() => setTab("staging")}>{t("p2.delivery.staging")}</button>
            <button class="btn" classList={{ active: tab() === "localsend" }} onClick={() => setTab("localsend")}>{t("settings.localsend")}</button>
            <button class="btn" onClick={props.onClose}>{t("dialog.close")}</button>
          </header>
          <Show when={error()}>{(msg) => <p class="error">{msg()}</p>}</Show>
          <Show when={notice()}>{(msg) => <p class="preview-hint">{msg()}</p>}</Show>

          <Show when={tab() === "staging"}>
            <div class="network-body">
              <div class="network-row">
                <span class="network-host">{t("p2.delivery.currentDir", props.currentPath)}</span>
                <button
                  class="btn"
                  onClick={() =>
                    run(async () => {
                      setEntries(await deliveryAddStaging([props.currentPath]));
                      setNotice(t("p2.delivery.staged"));
                    })
                  }
                >
                  {t("p2.delivery.stageCurrent")}
                </button>
                <button
                  class="btn"
                  onClick={() =>
                    run(async () => {
                      await deliveryClearStaging();
                      setEntries([]);
                      setNotice(t("p2.delivery.cleared"));
                    })
                  }
                >
                  {t("p2.delivery.clear")}
                </button>
              </div>
              <For each={entries()} fallback={<p class="preview-hint">{t("p2.delivery.empty")}</p>}>
                {(entry) => (
                  <div class="network-row">
                    <span class="network-name">{entry.name}</span>
                    <span class="network-host">{entry.currentLocation ?? entry.location}</span>
                    <button class="btn" onClick={() => props.onOpenDirectory(entry.currentLocation ?? entry.location)}>{t("network.open")}</button>
                    <button
                      class="btn"
                      onClick={() =>
                        run(async () => {
                          setEntries(await deliveryRemoveStaging(entry.id));
                        })
                      }
                    >
                      {t("settings.remove")}
                    </button>
                  </div>
                )}
              </For>
              <Show when={entries().length > 0}>
                <div class="network-row">
                  <button
                    class="btn"
                    disabled={!airdropOk()}
                    title={airdropOk() ? "" : t("p2.delivery.needsBridge")}
                    onClick={() =>
                      run(async () => {
                        await airdropSend(entries().map((e) => e.currentLocation ?? e.location));
                        setNotice(t("p2.delivery.airdropSent"));
                      })
                    }
                  >
                    {t("p2.delivery.airdropSend")}
                  </button>
                  <button
                    class="btn"
                    onClick={() =>
                      run(async () => {
                        if (menuBar()) {
                          await deliveryMenuBarStop();
                          setMenuBar(false);
                          setNotice(t("p2.delivery.menuBarOff"));
                        } else {
                          await deliveryMenuBarStart();
                          setMenuBar(true);
                          setNotice(t("p2.delivery.menuBarOn"));
                        }
                      })
                    }
                  >
                    {menuBar() ? t("p2.delivery.menuBarStop") : t("p2.delivery.menuBarStart")}
                  </button>
                </div>
              </Show>
            </div>
          </Show>

          <Show when={tab() === "localsend"}>
            <div class="network-body">
              <Show when={status()}>
                {(s) => (
                  <>
                    <div class="network-row">
                      <span class="network-badge">{s().running ? t("p2.localsend.receiving", s().listeningPort) : t("p2.localsend.notRunning")}</span>
                      <span class="network-host">{t("p2.localsend.fingerprint", s().fingerprint.slice(0, 16))}</span>
                      <button
                        class="btn"
                        onClick={() =>
                          run(async () => {
                            const next = await localsendSetEnabled(!s().enabled);
                            setStatus(next);
                          })
                        }
                      >
                        {s().enabled ? t("p2.localsend.disableReceive") : t("p2.localsend.enableReceive")}
                      </button>
                      <button
                        class="btn"
                        disabled={!s().enabled || s().running}
                        onClick={() =>
                          run(async () => {
                            setStatus(await localsendStart());
                            setNotice(t("p2.localsend.started"));
                          })
                        }
                      >
                        {t("p2.localsend.startReceiving")}
                      </button>
                      <button
                        class="btn"
                        disabled={!s().running}
                        onClick={() =>
                          run(async () => {
                            setStatus(await localsendStop());
                            setNotice(t("p2.localsend.stopped"));
                          })
                        }
                      >
                        {t("p2.localsend.stopReceiving")}
                      </button>
                    </div>
                    <div class="network-row">
                      <input class="network-input" placeholder={t("p2.localsend.aliasPlaceholder")} value={alias()} onInput={(e) => setAlias(e.currentTarget.value)} />
                      <button
                        class="btn"
                        onClick={() =>
                          run(async () => {
                            setStatus(await localsendSetAlias(alias()));
                            setNotice(t("p2.localsend.aliasSaved"));
                          })
                        }
                      >
                        {t("p2.localsend.saveAlias")}
                      </button>
                    </div>
                    <div class="network-row">
                      <input class="network-input" placeholder={t("p2.localsend.dirPlaceholder")} value={receiveDir()} onInput={(e) => setReceiveDir(e.currentTarget.value)} />
                      <button
                        class="btn"
                        onClick={() =>
                          run(async () => {
                            setStatus(await localsendSetReceiveDirectory(receiveDir()));
                            setNotice(t("p2.localsend.dirSaved"));
                          })
                        }
                      >
                        {t("p2.localsend.saveDir")}
                      </button>
                    </div>
                  </>
                )}
              </Show>
              <h4>{t("p2.localsend.sendToDevice")}</h4>
              <div class="network-row">
                <input class="network-input" placeholder={t("p2.localsend.peerIp")} value={address()} onInput={(e) => setAddress(e.currentTarget.value)} />
                <input class="network-input tiny" placeholder={t("ui.497")} value={port()} onInput={(e) => setPort(e.currentTarget.value)} />
                <button
                  class="btn"
                  onClick={() =>
                    run(async () => {
                      const found = await localsendConnect(address(), Number(port()) || 53317);
                      setDevice(found);
                      setNotice(t("p2.localsend.connected", found.alias, found.address, found.port));
                    })
                  }
                >
                  {t("network.connect-short")}
                </button>
              </div>
              <Show when={device()}>
                {(d) => (
                  <>
                    <p class="preview-hint">{t("p2.localsend.target", d().alias, `${d().address}:${d().port}`)}</p>
                    <div class="network-row">
                      <input
                        class="network-input"
                        placeholder={t("p2.localsend.pathsPlaceholder")}
                        value={sendPaths()}
                        onInput={(e) => setSendPaths(e.currentTarget.value)}
                      />
                      <button
                        class="btn"
                        onClick={() =>
                          run(async () => {
                            const paths = sendPaths()
                              .split(/[\n,]/)
                              .map((p) => p.trim())
                              .filter(Boolean);
                            await sendToDevice(d(), paths);
                          })
                        }
                      >
                        {t("context.send")}
                      </button>
                    </div>
                  </>
                )}
              </Show>
              <button
                class="btn"
                onClick={() =>
                  run(async () => {
                    await refreshStatus();
                  })
                }
              >
                {t("p2.refreshStatus")}
              </button>
            </div>
          </Show>
        </div>
      </div>

      <Modal
        open={pinOpen()}
        title={t("ui.500")}
        onClose={() => setPinOpen(false)}
        footer={
          <>
            <button class="btn" onClick={() => setPinOpen(false)}>
              {t("settings.cancel")}
            </button>
            <button
              class="btn btn-primary"
              disabled={pinValue().trim().length === 0}
              onClick={() => {
                const target = device();
                const paths = sendPaths()
                  .split(/[\n,]/)
                  .map((p) => p.trim())
                  .filter(Boolean);
                if (target) void sendToDevice(target, paths, pinValue().trim());
              }}
            >
              {t("dialog.confirm")}
            </button>
          </>
        }
      >
        <label class="modal-field">
          {t("ui.501")}
          <input
            class="modal-input"
            value={pinValue()}
            onInput={(e) => setPinValue(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") e.currentTarget.blur();
            }}
          />
        </label>
        <Show when={pinError()}>{(msg) => <p class="error">{msg()}</p>}</Show>
      </Modal>

      <Show when={incoming()}>
        {(request) => (
          <Modal
            open
            title={t("ui.503")}
            onClose={() => void respondIncoming(false)}
            footer={
              <>
                <button class="btn" onClick={() => void respondIncoming(false)}>
                  {t("settings.cancel")}
                </button>
                <button class="btn btn-primary" onClick={() => void respondIncoming(true)}>
                  {t("dialog.confirm")}
                </button>
              </>
            }
          >
            <div class="modal-field">
              {t("ui.504")}
              <strong>{request().alias}</strong>
            </div>
            <div class="modal-field">
              {t("p2.localsend.filesSummary", request().files.length, formatSize(request().files.reduce((sum, f) => sum + f.size, 0)))}
              <div class="network-body">
                <For each={request().files}>
                  {(file) => (
                    <div class="network-row">
                      <span class="network-name">{file.fileName}</span>
                      <span class="network-host">{formatSize(file.size)}</span>
                    </div>
                  )}
                </For>
              </div>
            </div>
            <div class="modal-field">
              {t("ui.505")}
              <div style={{ display: "flex", gap: "8px", "align-items": "center" }}>
                <span style={{ flex: "1", overflow: "hidden", "text-overflow": "ellipsis" }} title={incomingDir()}>
                  {incomingDir()}
                </span>
                <button
                  class="btn"
                  onClick={() =>
                    void run(async () => {
                      const picked = await chooseFolder();
                      if (picked) setIncomingDir(picked);
                    })
                  }
                >
                  {t("settings.choose_folder")}
                </button>
              </div>
            </div>
          </Modal>
        )}
      </Show>
    </Show>
  );
}
