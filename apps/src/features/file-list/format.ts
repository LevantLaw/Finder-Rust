/** 把字节数格式化成便于阅读的大小（1024 进位，最多两位小数）。 */
export function formatSize(bytes: number): string {
  if (bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB", "PB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  const rounded = Math.round(value * 100) / 100;
  return `${rounded} ${units[unit]}`;
}

/** 按大小分组。 */
export function sizeGroup(bytes: number): string {
  if (bytes === 0) return "空文件";
  if (bytes < 1024) return "小于 1 KB";
  if (bytes < 1024 * 1024) return "小于 1 MB";
  if (bytes < 100 * 1024 * 1024) return "1-100 MB";
  if (bytes < 1024 * 1024 * 1024) return "100 MB-1 GB";
  return "大于 1 GB";
}
