import type { FileEntry } from "../../lib/ipc";

const KIND_LABELS: Record<string, string> = {
  image: "图像",
  video: "视频",
  audio: "音频",
  pdf: "PDF 文档",
  doc: "文稿",
  sheet: "表格",
  slide: "演示文稿",
  text: "纯文本文稿",
  markdown: "Markdown 文稿",
  code: "源代码",
  archive: "归档",
  "disk-image": "磁盘映像",
  font: "字体",
  executable: "应用程序",
  generic: "文件",
};

/** 把条目的图标描述符翻译成界面上的「种类」文案。 */
export function kindLabel(entry: Pick<FileEntry, "kind" | "icon">): string {
  if (entry.kind === "directory") return "文件夹";
  if (entry.kind === "symlink") return "替身";
  const icon = entry.icon;
  if (icon.variant === "fileType") return KIND_LABELS[icon.key] ?? "文件";
  if (icon.variant === "composite" && icon.base.variant === "fileType") {
    return KIND_LABELS[icon.base.key] ?? "文件";
  }
  if (icon.variant === "appIcon") return "应用程序";
  if (icon.variant === "thumbnail") return "媒体文件";
  return "文件";
}

function pad(value: number): string {
  return value < 10 ? `0${value}` : String(value);
}

/** 毫秒时间戳 → 本地时间 YYYY-MM-DD HH:mm；无效值返回破折号。 */
export function formatTimestamp(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms)) return "—";
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) return "—";
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}
