// 前端唯一允许接触 IPC 的模块；feature 与组件只调用这里导出的函数。
import { Channel } from "@tauri-apps/api/core";
import { appIconSrc } from "./icon-data-url";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  commands,
  type AppError_Serialize,
  type BridgeStatus,
  type MigrationStatus_Serialize,
  type BatchRenameOptions,
  type BatchRenamePlan,
  type BatchRenamePreset,
  type BatchRenamePreviewItem,
  type BatchRenameOptions_Deserialize,
  type BatchRenameRequest_Deserialize,
  type BatchRenameRuleType,
  type BatchRenameRule,
  type BatchRenameRule_Deserialize,
  type OpReport,
  type ColorScheme,
  type ConflictAction,
  type DiagnosticsInfo,
  type DiskInfo_Serialize,
  type ConvertImageRequest_Deserialize,
  type ConvertDocumentRequest,
  type PhotoMetadata_Serialize,
  type PhotoCover,
  type PhotoAnalysis_Serialize,
  type PhotoAnalysisStats_Serialize,
  type PhotoClassification,
  type FaceObservation_Serialize,
  type InstalledPlugin_Serialize,
  type PluginCommand_Serialize,
  type PluginManifest_Serialize,
  type PluginExecuteRequest_Deserialize,
  type PluginExecutionResult_Serialize,
  type FileDeliveryEntry_Serialize,
  type FileEntry_Serialize,
  type FavoriteFolder_Serialize,
  type IconDescriptor_Serialize,
  type ListDirRequest_Deserialize,
  type DefaultFolderHandlerStatus,
  type LocalSendDevice,
  type LocalSendIncomingRequest,
  type LocalSendSendResult,
  type LocalSendStatus,
  type SandboxStatus,
  type ListDirBatch_Serialize,
  type ListDirResponse_Serialize,
  type MindNode_Serialize,
  type Mindmap_Serialize,
  type MountInfo,
  type NetworkLocation,
  type NetworkMountAddress_Serialize,
  type NetworkServer,
  type PreviewContent_Serialize,
  type PreviewKind,
  type SearchHit,
  type SearchOptions,
  type SearchRequest_Deserialize,
  type SearchStatus,
  type SearchStreamEvent_Serialize,
  type SftpConnectionRequest_Deserialize,
  type SftpEntry,
  type Shortcut,
  type Tag_Serialize,
  type ThemeSettings,
  type SidebarItem_Serialize,
  type SidebarSection_Serialize,
  type SidebarSnapshot_Serialize,
  type TaskConflictOverride,
  type TaskKind,
  type TaskSnapshot_Serialize,
  type TaskStatus,
} from "./bindings";

export type { AppError_Serialize as AppError, FileEntry_Serialize as FileEntry, IconDescriptor_Serialize as IconDescriptor };
export type { SidebarItem_Serialize as SidebarItem, SidebarSection_Serialize as SidebarSection, SidebarSnapshot_Serialize as SidebarSnapshot };
export type { ConflictAction };
export type { ColorScheme, DiagnosticsInfo, SearchHit, SearchOptions, SearchStatus, Shortcut, ThemeSettings };
export type SearchStreamEvent = SearchStreamEvent_Serialize;
export type Tag = Tag_Serialize;
export type FavoriteFolder = FavoriteFolder_Serialize;
export type { MountInfo, NetworkLocation, NetworkServer, SftpEntry };
export type FileDeliveryEntry = FileDeliveryEntry_Serialize;
export type DiskInfo = DiskInfo_Serialize;
export type PhotoMetadata = PhotoMetadata_Serialize;
export type { PhotoCover };
export type PhotoAnalysis = PhotoAnalysis_Serialize;
export type PhotoAnalysisStats = PhotoAnalysisStats_Serialize;
export type { PhotoClassification };
export type FaceObservation = FaceObservation_Serialize;
export type InstalledPlugin = InstalledPlugin_Serialize;
export type PluginCommand = PluginCommand_Serialize;
export type PluginManifest = PluginManifest_Serialize;
export type PluginExecuteRequest = PluginExecuteRequest_Deserialize;
export type PluginExecutionResult = PluginExecutionResult_Serialize;
export type MigrationStatus = MigrationStatus_Serialize;
export type { DefaultFolderHandlerStatus, LocalSendDevice, LocalSendIncomingRequest, LocalSendSendResult, LocalSendStatus, SandboxStatus };
export type NetworkMountAddress = NetworkMountAddress_Serialize;
export type SftpConnectionRequest = SftpConnectionRequest_Deserialize;
export type { BatchRenameOptions, BatchRenamePlan, BatchRenamePreviewItem, BatchRenamePreset, BatchRenameRule, OpReport };
export type { BatchRenameOptions_Deserialize, BatchRenameRequest_Deserialize, BatchRenameRule_Deserialize, BatchRenameRuleType };
export type { TaskConflictOverride, TaskKind, TaskStatus };
export type TaskSnapshot = TaskSnapshot_Serialize;
export type DirResponse = ListDirResponse_Serialize;
export type PreviewContent = PreviewContent_Serialize;
export type { MindNode_Serialize as MindNode, Mindmap_Serialize as Mindmap, PreviewKind };

export type ListDirOptions = {
  includeHidden?: boolean;
  offset?: number;
  limit?: number;
  requestId?: string;
};

export async function listDir(path: string, options: ListDirOptions = {}): Promise<DirResponse> {
  const request: ListDirRequest_Deserialize = {
    path,
    includeHidden: options.includeHidden ?? false,
    offset: options.offset ?? 0,
    limit: options.limit,
    requestId: options.requestId,
  };
  return commands.listDir(request);
}

export async function cancelRequest(requestId: string): Promise<void> {
  await commands.cancelRequest(requestId);
}

/** 流式目录加载：后端按 256 条一批推送，前端收到首批即可渲染。 */
export async function streamDir(
  path: string,
  options: ListDirOptions,
  onBatch: (batch: ListDirBatch_Serialize) => void,
): Promise<void> {
  const request: ListDirRequest_Deserialize = {
    path,
    includeHidden: options.includeHidden ?? false,
    offset: options.offset ?? 0,
    limit: options.limit,
    requestId: options.requestId,
  };
  const channel = new Channel<ListDirBatch_Serialize>();
  channel.onmessage = onBatch;
  await commands.streamDir(request, channel);
}

/** 监听当前打开的目录；外部增删改会触发 `directory-changed`。 */
export async function watchDirectory(path: string): Promise<void> {
  await commands.watchDirectory(path);
}

export async function unwatchDirectory(path: string): Promise<void> {
  await commands.unwatchDirectory(path);
}

export async function onDirectoryChanged(handler: (paths: string[]) => void): Promise<UnlistenFn> {
  return listen<string[]>("directory-changed", (event) => handler(event.payload));
}

/** 读取或生成缓存缩略图，返回缓存文件路径；失败时返回 null。 */
export async function thumbnail(path: string, maxPixelSize = 256): Promise<string | null> {
  return commands.thumbnail(path, maxPixelSize);
}

export async function sidebarSnapshot(): Promise<SidebarSnapshot_Serialize> {
  return commands.sidebarSnapshot();
}

export type DatabaseStorageStatus = { totalBytes: number; freeBytes: number; incremental: boolean };
export type DatabaseOptimizationResult = {
  beforeBytes: number;
  afterBytes: number;
  freedBytes: number;
  incremental: boolean;
};
export type AppCandidate = {
  bundleId: string;
  name: string;
  path: string;
  iconBase64?: string | null;
};
export type InstalledApp = AppCandidate;
export type OpenWithApp = {
  id: number;
  bundleId: string;
  label: string;
  isTopLevel: boolean;
  sortOrder: number;
  iconBase64?: string | null;
};
export type ChosenApplication = AppCandidate;
export type DefaultApplication = {
  bundleId: string | null;
  path: string | null;
  name?: string | null;
  iconBase64?: string | null;
};

export { appIconSrc };

function parseJson<T>(raw: string): T {
  return JSON.parse(raw) as T;
}

export async function databaseStorageStatus(): Promise<DatabaseStorageStatus> {
  return parseJson<DatabaseStorageStatus>(await commands.databaseStorageStatus());
}

export async function optimizeDatabase(): Promise<DatabaseOptimizationResult> {
  return parseJson<DatabaseOptimizationResult>(await commands.optimizeDatabase());
}

export async function listInstalledApps(includeIcons = false): Promise<InstalledApp[]> {
  return parseJson<InstalledApp[]>(await commands.listInstalledApps(includeIcons));
}

export async function applicationsForPath(path: string): Promise<AppCandidate[]> {
  return parseJson<AppCandidate[]>(await commands.applicationsForPath(path));
}

export async function applicationsForExtension(extension: string): Promise<AppCandidate[]> {
  return parseJson<AppCandidate[]>(await commands.applicationsForExtension(extension));
}

export async function applicationsForExtensions(extensions: string[]): Promise<AppCandidate[][]> {
  return parseJson<AppCandidate[][]>(await commands.applicationsForExtensions(extensions));
}

export async function setDefaultApplicationForExtension(extension: string, bundleId: string): Promise<boolean> {
  return commands.setDefaultApplicationForExtension(extension, bundleId);
}

export async function listOpenWithApps(): Promise<OpenWithApp[]> {
  return parseJson<OpenWithApp[]>(await commands.listOpenWithApps());
}

export async function addOpenWithApp(bundleId: string, label: string, isTopLevel: boolean): Promise<OpenWithApp[]> {
  return parseJson<OpenWithApp[]>(await commands.addOpenWithApp(bundleId, label, isTopLevel));
}

export async function updateOpenWithApp(
  id: number,
  label: string | null,
  isTopLevel: boolean | null,
): Promise<OpenWithApp[]> {
  return parseJson<OpenWithApp[]>(await commands.updateOpenWithApp(id, label, isTopLevel));
}

export async function removeOpenWithApp(id: number): Promise<OpenWithApp[]> {
  return parseJson<OpenWithApp[]>(await commands.removeOpenWithApp(id));
}

export async function chooseFolder(): Promise<string | null> {
  return commands.chooseFolder();
}

export async function sandboxStatus(): Promise<SandboxStatus> {
  return commands.sandboxStatus();
}

export async function sandboxRetryUnavailable(): Promise<SandboxStatus> {
  return commands.sandboxRetryUnavailable();
}

export async function revokeFolderAccess(path: string): Promise<void> {
  await commands.revokeFolderAccess(path);
}

export async function defaultFolderHandlerStatus(): Promise<DefaultFolderHandlerStatus> {
  return commands.defaultFolderHandlerStatus();
}

export async function setDefaultFolderHandler(restore: boolean): Promise<string> {
  return commands.setDefaultFolderHandler(restore);
}

export async function runHomeScript(
  path: string,
  name: string,
  command: string,
  shell: string,
  workingDirectory: string,
): Promise<void> {
  await commands.runHomeScript(path, name, command, shell, workingDirectory);
}

export async function openUrl(url: string): Promise<void> {
  await commands.openUrl(url);
}

export async function openEntries(paths: string[]): Promise<void> {
  await commands.openEntries(paths);
}

export async function openWithApp(paths: string[], bundleId: string): Promise<void> {
  await commands.openWithApp(paths, bundleId);
}

export async function revealInFinder(paths: string[]): Promise<void> {
  await commands.revealInFinder(paths);
}

export async function openInTerminal(path: string): Promise<void> {
  await commands.openInTerminal(path);
}

export async function chooseApplication(): Promise<ChosenApplication | null> {
  const raw = await commands.chooseApplication();
  return raw ? parseJson<ChosenApplication>(raw) : null;
}

export async function defaultApplication(path: string): Promise<DefaultApplication | null> {
  const raw = await commands.defaultApplication(path);
  return raw ? parseJson<DefaultApplication>(raw) : null;
}

export async function applicationPathForBundleId(bundleId: string): Promise<string | null> {
  return commands.applicationPathForBundleId(bundleId);
}

export async function iconForPath(path: string): Promise<string | null> {
  return commands.iconForPath(path);
}

export async function iconsForPaths(paths: string[]): Promise<(string | null)[]> {
  return commands.iconsForPaths(paths);
}

export async function newWindow(): Promise<string> {
  return commands.newWindow();
}

export async function getSetting(key: string): Promise<string | null> {
  return commands.getSetting(key);
}

/** 设置写入成功后广播，供不经过共享 signal 的调用方（如设置页）触发实时更新。 */
export const SETTING_CHANGED_EVENT = "app-setting-changed";

export async function setSetting(key: string, value: string): Promise<void> {
  await commands.setSetting(key, value);
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent(SETTING_CHANGED_EVENT, { detail: { key, value } }));
  }
}

export async function getDirectoryPreferences(path: string): Promise<string | null> {
  return commands.getDirectoryPreferences(path);
}

export async function saveDirectoryPreferences(path: string, json: string): Promise<void> {
  await commands.saveDirectoryPreferences(path, json);
}

export async function copyEntries(sources: string[], destDir: string, conflict: ConflictAction = "keepBoth"): Promise<OpReport> {
  return commands.copyEntries(sources, destDir, conflict);
}

export async function findConflicts(sources: string[], destDir: string): Promise<string[]> {
  return commands.findConflicts(sources, destDir);
}

export async function enqueueTask(
  kind: TaskKind,
  sources: string[],
  destDir: string | null,
  conflict: ConflictAction,
): Promise<string> {
  return commands.enqueueTask(kind, sources, destDir, conflict);
}

export async function enqueueTaskWithConflicts(
  kind: TaskKind,
  sources: string[],
  destDir: string | null,
  conflict: ConflictAction,
  conflicts: TaskConflictOverride[],
): Promise<string> {
  return commands.enqueueTaskWithConflicts(kind, sources, destDir, conflict, conflicts);
}

export async function startTask(id: string): Promise<void> {
  await commands.startTask(id);
}

export async function pauseTask(id: string): Promise<void> {
  await commands.pauseTask(id);
}

export async function resumeTask(id: string): Promise<void> {
  await commands.resumeTask(id);
}

export async function cancelTask(id: string): Promise<void> {
  await commands.cancelTask(id);
}

export async function retryTask(id: string): Promise<void> {
  await commands.retryTask(id);
}

export async function undoTask(id: string): Promise<void> {
  await commands.undoTask(id);
}

export async function taskSnapshot(): Promise<TaskSnapshot[]> {
  return (await commands.taskSnapshot()) as TaskSnapshot_Serialize[];
}

export async function undoLastOperation(): Promise<string | null> {
  return commands.undoLastOperation();
}

export async function moveEntries(sources: string[], destDir: string, conflict: ConflictAction = "keepBoth"): Promise<OpReport> {
  return commands.moveEntries(sources, destDir, conflict);
}

export async function deleteToTrash(paths: string[]): Promise<OpReport> {
  return commands.deleteToTrash(paths);
}

export async function deletePermanent(paths: string[]): Promise<OpReport> {
  return commands.deletePermanent(paths);
}

export async function putBackFromTrash(paths: string[]): Promise<OpReport> {
  return commands.putBackFromTrash(paths);
}

export async function emptyTrash(): Promise<void> {
  await commands.emptyTrash();
}

export async function createFolder(parent: string, name: string): Promise<string> {
  return commands.createFolder(parent, name);
}

export async function createFile(parent: string, name: string): Promise<string> {
  return commands.createFile(parent, name);
}

export async function renameEntry(path: string, newName: string): Promise<string> {
  return commands.renameEntry(path, newName);
}

export async function previewFile(path: string): Promise<PreviewContent_Serialize> {
  return commands.previewFile(path);
}

export async function listShortcuts(): Promise<Shortcut[]> {
  return commands.listShortcuts();
}

export async function setShortcut(id: string, binding: string): Promise<Shortcut[]> {
  return commands.setShortcut(id, binding);
}

export async function resetShortcut(id: string): Promise<Shortcut[]> {
  return commands.resetShortcut(id);
}

export async function resetAllShortcuts(): Promise<Shortcut[]> {
  return commands.resetAllShortcuts();
}

export async function diagnosticsInfo(): Promise<DiagnosticsInfo> {
  return commands.diagnosticsInfo();
}

export async function getTheme(): Promise<ThemeSettings> {
  return commands.getTheme();
}

export async function saveTheme(settings: ThemeSettings): Promise<ThemeSettings> {
  return commands.saveTheme(settings);
}

export async function searchFiles(
  query: string,
  options: { root?: string; limit?: number; searchOptions?: SearchOptions } = {},
): Promise<SearchHit[]> {
  const request: SearchRequest_Deserialize = {
    query,
    root: options.root,
    limit: options.limit ?? 500,
    options: options.searchOptions,
  };
  return commands.searchFiles(request);
}

/** 流式搜索：索引补全过程中通过 channel 多次推送结果快照。 */
export async function searchStream(
  request: SearchRequest_Deserialize,
  requestId: string,
  onEvent: (event: SearchStreamEvent) => void,
): Promise<void> {
  const channel = new Channel<SearchStreamEvent>();
  channel.onmessage = onEvent;
  await commands.searchStream(request, requestId, channel);
}

export async function cancelSearch(requestId: string): Promise<void> {
  return commands.cancelSearch(requestId);
}

export async function indexDirectory(root: string): Promise<SearchStatus> {
  return commands.indexDirectory(root);
}

export async function searchStatus(): Promise<SearchStatus> {
  return commands.searchStatus();
}

export async function previewBatchRename(
  request: BatchRenameRequest_Deserialize,
): Promise<BatchRenamePlan> {
  return commands.previewBatchRename(request);
}

export async function executeBatchRename(
  request: BatchRenameRequest_Deserialize,
): Promise<OpReport> {
  return commands.executeBatchRename(request);
}

export async function undoBatchRename(): Promise<OpReport> {
  return commands.undoBatchRename();
}

export async function listBatchRenamePresets(): Promise<BatchRenamePreset[]> {
  return commands.listBatchRenamePresets();
}

export async function saveBatchRenamePreset(preset: BatchRenamePreset): Promise<BatchRenamePreset[]> {
  return commands.saveBatchRenamePreset(preset);
}

export async function deleteBatchRenamePreset(name: string): Promise<BatchRenamePreset[]> {
  return commands.deleteBatchRenamePreset(name);
}

export async function networkParseMountAddress(input: string): Promise<NetworkMountAddress> {
  return commands.networkParseMountAddress(input);
}

export async function networkMount(input: string): Promise<MountInfo> {
  return commands.networkMount(input);
}

export async function networkUnmount(mountPoint: string): Promise<void> {
  await commands.networkUnmount(mountPoint);
}

export async function networkListMounts(): Promise<MountInfo[]> {
  return commands.networkListMounts();
}

export async function networkDiscover(timeoutMs = 2000): Promise<NetworkServer[]> {
  return commands.networkDiscover(timeoutMs);
}

export async function networkListLocations(): Promise<NetworkLocation[]> {
  return commands.networkListLocations();
}

export async function networkSaveLocation(location: NetworkLocation): Promise<NetworkLocation[]> {
  return commands.networkSaveLocation(location);
}

export async function networkDeleteLocation(id: string): Promise<NetworkLocation[]> {
  return commands.networkDeleteLocation(id);
}

export async function sftpHostFingerprint(request: SftpConnectionRequest): Promise<string> {
  return commands.sftpHostFingerprint(request);
}

export async function sftpList(request: SftpConnectionRequest, path: string): Promise<SftpEntry[]> {
  return commands.sftpList(request, path);
}

export async function sftpRead(request: SftpConnectionRequest, path: string): Promise<Uint8Array> {
  const data = await commands.sftpRead(request, path);
  return Uint8Array.from(data);
}

export async function sftpWrite(request: SftpConnectionRequest, path: string, data: Uint8Array): Promise<void> {
  await commands.sftpWrite(request, path, Array.from(data));
}

export async function deliveryListStaging(): Promise<FileDeliveryEntry[]> {
  return commands.deliveryListStaging();
}

export async function deliveryAddStaging(paths: string[]): Promise<FileDeliveryEntry[]> {
  return commands.deliveryAddStaging(paths);
}

export async function deliveryRemoveStaging(id: string): Promise<FileDeliveryEntry[]> {
  return commands.deliveryRemoveStaging(id);
}

export async function deliveryClearStaging(): Promise<void> {
  await commands.deliveryClearStaging();
}

export async function deliveryUpdateStaging(id: string, currentLocation: string | null): Promise<FileDeliveryEntry[]> {
  return commands.deliveryUpdateStaging(id, currentLocation);
}

export async function localsendStatus(): Promise<LocalSendStatus> {
  return commands.localsendStatus();
}

export async function localsendSetEnabled(enabled: boolean): Promise<LocalSendStatus> {
  return commands.localsendSetEnabled(enabled);
}

export async function localsendSetAlias(alias: string): Promise<LocalSendStatus> {
  return commands.localsendSetAlias(alias);
}

export async function localsendSetReceiveDirectory(path: string): Promise<LocalSendStatus> {
  return commands.localsendSetReceiveDirectory(path);
}

export async function localsendStart(): Promise<LocalSendStatus> {
  return commands.localsendStart();
}

export async function localsendStop(): Promise<LocalSendStatus> {
  return commands.localsendStop();
}

export async function localsendConnect(address: string, port: number): Promise<LocalSendDevice> {
  return commands.localsendConnect(address, port);
}

export async function localsendSend(
  device: LocalSendDevice,
  paths: string[],
  pin?: string | null,
): Promise<LocalSendSendResult> {
  return commands.localsendSend(device, paths, pin ?? null);
}

export async function localsendPendingIncoming(): Promise<LocalSendIncomingRequest | null> {
  return commands.localsendPendingIncoming();
}

export async function localsendRespondIncoming(
  id: string,
  accepted: boolean,
  directory?: string | null,
): Promise<void> {
  await commands.localsendRespondIncoming(id, accepted, directory ?? null);
}

export async function airdropSupported(): Promise<boolean> {
  return commands.airdropSupported();
}

export async function airdropSend(paths: string[]): Promise<void> {
  await commands.airdropSend(paths);
}

export async function diskList(): Promise<DiskInfo[]> {
  return commands.diskList();
}

export async function diskEject(path: string): Promise<void> {
  await commands.diskEject(path);
}

export async function photoMetadata(path: string): Promise<PhotoMetadata> {
  return commands.photoMetadata(path);
}

export async function photoFolderCover(directory: string): Promise<PhotoCover | null> {
  return commands.photoFolderCover(directory);
}

/** 调用 macOS Vision 分析图片：场景分类、AI 标签、OCR 与人脸观测。 */
export async function photoAnalyze(path: string): Promise<PhotoAnalysis> {
  return commands.photoAnalyze(path);
}

/** 读取照片 AI 分析的持久化统计（已分析、带标签、OCR 命中、失败数与最近时间）。 */
export async function photoAnalysisStats(): Promise<PhotoAnalysisStats> {
  return commands.photoAnalysisStats();
}

export async function fileHash(path: string): Promise<string> {
  return commands.fileHash(path);
}

export async function tagsFor(path: string): Promise<Tag[]> {
  return commands.tagsFor(path);
}

export async function listTags(): Promise<Tag[]> {
  return commands.listTags();
}

export async function createTag(name: string, color: string | null = null): Promise<Tag> {
  return commands.createTag(name, color);
}

export async function deleteTag(id: string): Promise<void> {
  await commands.deleteTag(id);
}

export async function setFileTags(path: string, tagIds: string[]): Promise<void> {
  await commands.setFileTags(path, tagIds);
}

export async function pathsForTag(tagId: string): Promise<string[]> {
  return commands.pathsForTag(tagId);
}

export async function listFavoriteFolders(): Promise<FavoriteFolder[]> {
  return commands.listFavoriteFolders();
}

export async function convertImage(request: ConvertImageRequest_Deserialize): Promise<void> {
  await commands.convertImage(request);
}

export async function convertDocument(request: ConvertDocumentRequest): Promise<void> {
  await commands.convertDocument(request);
}

export async function listPlugins(): Promise<InstalledPlugin[]> {
  return commands.listPlugins();
}

export async function refreshPlugins(): Promise<InstalledPlugin[]> {
  return commands.refreshPlugins();
}

export async function pluginSetEnabled(pluginId: string, enabled: boolean): Promise<void> {
  await commands.pluginSetEnabled(pluginId, enabled);
}

export async function executePluginCommand(request: PluginExecuteRequest): Promise<PluginExecutionResult> {
  return commands.executePluginCommand(request);
}

export function isAppError(err: unknown): err is AppError_Serialize {
  return typeof err === "object" && err !== null && "code" in err && "message" in err;
}

export function errorText(err: unknown): string {
  if (isAppError(err)) return `${err.code}: ${err.message}`;
  if (err instanceof Error) return err.message;
  return String(err);
}

export async function quicklookOpen(path: string): Promise<void> {
  await commands.quicklookOpen(path);
}

/** 从应用内拖出文件到访达或其他应用；坐标是相对 webview 的 CSS 像素。 */
export async function startFileDrag(
  paths: string[],
  x: number,
  y: number,
  sourceDir?: string,
): Promise<void> {
  await commands.startFileDrag(paths, x, y, sourceDir ?? null);
}

/** 落点是否来自应用内拖拽；是则返回源目录。 */
export async function internalDragSource(paths: string[]): Promise<string | null> {
  return commands.internalDragSource(paths);
}

export async function copyFilePromises(paths: string[]): Promise<void> {
  await commands.copyFilePromises(paths);
}

export async function bridgeStatus(): Promise<BridgeStatus> {
  return commands.bridgeStatus();
}

export async function deliveryMenuBarRunning(): Promise<boolean> {
  return commands.deliveryMenuBarRunning();
}

export async function deliveryMenuBarStart(): Promise<void> {
  await commands.deliveryMenuBarStart();
}

export async function deliveryMenuBarStop(): Promise<void> {
  await commands.deliveryMenuBarStop();
}

export async function migrationStatus(): Promise<MigrationStatus> {
  return commands.migrationStatus();
}

export async function migrateData(): Promise<MigrationStatus> {
  return commands.migrateData();
}

export async function rollbackMigration(): Promise<MigrationStatus> {
  return commands.rollbackMigration();
}
