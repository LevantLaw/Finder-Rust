// 缩略图开关与文件类型的对应关系；纯函数，前端视图与测试共用。

export type ThumbnailSettingKey =
  | "document_thumbnails"
  | "document_thumbnails_pdf"
  | "document_thumbnails_office"
  | "document_thumbnails_text"
  | "document_thumbnails_image"
  | "document_thumbnails_audio"
  | "document_thumbnails_video";

export const THUMBNAIL_SETTING_KEYS: readonly ThumbnailSettingKey[] = [
  "document_thumbnails",
  "document_thumbnails_pdf",
  "document_thumbnails_office",
  "document_thumbnails_text",
  "document_thumbnails_image",
  "document_thumbnails_audio",
  "document_thumbnails_video",
];

export type ThumbnailSettings = Record<ThumbnailSettingKey, boolean>;

export const DEFAULT_THUMBNAIL_SETTINGS: ThumbnailSettings = {
  document_thumbnails: true,
  document_thumbnails_pdf: true,
  document_thumbnails_office: true,
  document_thumbnails_text: true,
  document_thumbnails_image: true,
  document_thumbnails_audio: true,
  document_thumbnails_video: true,
};

export type ThumbnailCategory = "pdf" | "office" | "text" | "image" | "audio" | "video";

const CATEGORY_BY_ICON_KEY: Record<string, ThumbnailCategory> = {
  pdf: "pdf",
  doc: "office",
  sheet: "office",
  slide: "office",
  text: "text",
  markdown: "text",
  image: "image",
  audio: "audio",
  video: "video",
};

const SETTING_KEY_BY_CATEGORY: Record<ThumbnailCategory, ThumbnailSettingKey> = {
  pdf: "document_thumbnails_pdf",
  office: "document_thumbnails_office",
  text: "document_thumbnails_text",
  image: "document_thumbnails_image",
  audio: "document_thumbnails_audio",
  video: "document_thumbnails_video",
};

export type ThumbnailEntry = {
  kind: string;
  icon: { variant: string; key?: string };
};

export function thumbnailCategoryForIconKey(key: string | undefined): ThumbnailCategory | null {
  return key ? CATEGORY_BY_ICON_KEY[key] ?? null : null;
}

export function thumbnailSettingKey(category: ThumbnailCategory): ThumbnailSettingKey {
  return SETTING_KEY_BY_CATEGORY[category];
}

/** 只有文件类型图标才需要请求缩略图；目录、应用图标和已有的 thumbnail 描述符直接渲染。 */
export function thumbnailCategory(entry: ThumbnailEntry): ThumbnailCategory | null {
  if (entry.kind === "directory" || entry.icon.variant !== "fileType") return null;
  return thumbnailCategoryForIconKey(entry.icon.key);
}

/** 总开关关闭时全部隐藏；分类开关只影响对应类型。 */
export function shouldShowThumbnail(entry: ThumbnailEntry, settings: ThumbnailSettings): boolean {
  if (!settings.document_thumbnails) return false;
  const category = thumbnailCategory(entry);
  if (!category) return false;
  return settings[thumbnailSettingKey(category)];
}


export const MIN_THUMBNAIL_SCALE = 2;
export const MAX_THUMBNAIL_PIXEL_SIZE = 2048;

/**
 * 按 CSS 显示尺寸与设备像素比计算缩略图请求像素尺寸：
 * 至少 2x（即使 1x 屏也按 2x 生成，避免缩放发虚），上限 2048。
 */
export function thumbnailPixelSize(
  cssSize: number,
  devicePixelRatio = 1,
  cap = MAX_THUMBNAIL_PIXEL_SIZE,
): number {
  const dpr = Number.isFinite(devicePixelRatio) && devicePixelRatio > 0 ? devicePixelRatio : 1;
  const scale = Math.max(dpr, MIN_THUMBNAIL_SCALE);
  const css = Number.isFinite(cssSize) && cssSize > 0 ? cssSize : 1;
  const requested = Math.ceil(css * scale);
  const max = Number.isFinite(cap) && cap > 0 ? Math.floor(cap) : MAX_THUMBNAIL_PIXEL_SIZE;
  return Math.max(1, Math.min(max, requested));
}

/** 组合 CSS 尺寸计算与调用方指定的最小像素尺寸，仍受 2048 上限约束。 */
export function resolveThumbnailPixelSize(
  cssSize: number,
  options: { devicePixelRatio?: number; minPixelSize?: number; cap?: number } = {},
): number {
  const cap = options.cap ?? MAX_THUMBNAIL_PIXEL_SIZE;
  const computed = thumbnailPixelSize(cssSize, options.devicePixelRatio ?? 1, cap);
  const min = Math.max(0, Math.floor(options.minPixelSize ?? 0));
  return Math.min(cap, Math.max(computed, min));
}
