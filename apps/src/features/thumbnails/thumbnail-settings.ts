// 全局缩略图开关：设置页写入，文件列表/网格/树形/分栏/画廊响应式读取。
import { createSignal } from "solid-js";
import { getSetting, setSetting } from "../../lib/ipc";
import { parseBool } from "../file-list/sort";
import {
  DEFAULT_THUMBNAIL_SETTINGS,
  THUMBNAIL_SETTING_KEYS,
  type ThumbnailSettingKey,
  type ThumbnailSettings,
} from "./thumbnail-policy";

const [thumbnailSettings, setThumbnailSettings] = createSignal<ThumbnailSettings>(DEFAULT_THUMBNAIL_SETTINGS);

export { thumbnailSettings };

/** 把设置页已经读到的原始值同步到全局 signal，不重复请求 IPC。 */
export function applyThumbnailSettings(
  raw: Partial<Record<ThumbnailSettingKey, string | null | undefined>>,
): void {
  setThumbnailSettings((previous) => {
    let changed = false;
    const next = { ...previous };
    for (const key of THUMBNAIL_SETTING_KEYS) {
      if (!(key in raw)) continue;
      const value = parseBool(raw[key], true);
      if (next[key] !== value) {
        next[key] = value;
        changed = true;
      }
    }
    return changed ? next : previous;
  });
}

export async function loadThumbnailSettings(): Promise<void> {
  const values: Partial<Record<ThumbnailSettingKey, string | null>> = {};
  await Promise.all(
    THUMBNAIL_SETTING_KEYS.map(async (key) => {
      values[key] = await getSetting(key).catch(() => null);
    }),
  );
  applyThumbnailSettings(values);
}

/** 立即更新视图，再写入 app_settings。 */
export function persistThumbnailSetting(key: ThumbnailSettingKey, checked: boolean): Promise<void> {
  setThumbnailSettings((previous) => ({ ...previous, [key]: checked }));
  return setSetting(key, checked ? "true" : "false");
}
