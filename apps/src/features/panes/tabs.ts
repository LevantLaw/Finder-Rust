// 默认打开路径解析。
import { normalizePath } from "../toolbar/path.ts";

export const DEFAULT_START_PATH = "~/Downloads/";

/** 把设置里的 DefaultStartPath 展开成绝对路径：空值用 ~/Downloads/，~ 开头展开为 home。 */
export function expandStartPath(raw: string | null | undefined, home: string): string {
  const value = raw?.trim() || DEFAULT_START_PATH;
  if (value.startsWith("~")) {
    const rest = value.slice(1).replace(/^\/+/, "");
    return normalizePath(rest ? `${home}/${rest}` : home);
  }
  return normalizePath(value);
}

/** 展开后的目录存在就用它，否则（含检查失败）回退 home。 */
export async function resolveDefaultStartPath(
  raw: string | null | undefined,
  home: string,
  dirExists: (target: string) => Promise<boolean>,
): Promise<string> {
  const expanded = expandStartPath(raw, home);
  try {
    if (await dirExists(expanded)) return expanded;
  } catch {
    // 检查失败按不存在处理。
  }
  return normalizePath(home);
}
