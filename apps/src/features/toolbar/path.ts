/** 路径解析：面包屑、上一级与规范化。 */
import { TRASH_PATH } from "../trash/trash.ts";

export type Crumb = { name: string; path: string };

/** 工作台视图的内部哨兵路径；对用户显示为 `~`。 */
export const HOME_PATH = "/@home";

/** 规范化路径：以 `/` 开头，去掉重复斜杠，非根时去掉末尾斜杠。 */
export function normalizePath(input: string): string {
  const trimmed = input.trim();
  if (!trimmed) return "/";
  const parts = trimmed.split("/").filter((part) => part.length > 0);
  return `/${parts.join("/")}`;
}

function normalizeHome(homeDir: string | null | undefined): string {
  if (!homeDir) return "";
  const trimmed = homeDir.trim();
  if (!trimmed) return "";
  const normalized = normalizePath(trimmed);
  return normalized === "/" ? "" : normalized;
}

/** 面向用户的路径：工作台与家目录下显示 `~` / `~/...`，其他路径原样。 */
export function displayPath(path: string, homeDir?: string | null): string {
  if (path === HOME_PATH) return "~/";
  if (path === TRASH_PATH) return "~/.Trash";
  const home = normalizeHome(homeDir);
  if (!home) return path;
  const normalized = normalizePath(path);
  if (normalized === home) return "~";
  if (normalized.startsWith(`${home}/`)) return `~${normalized.slice(home.length)}`;
  return path;
}

/** 把输入里的 `~` / `~/...` 展开为绝对路径；空串返回空，其他原样。 */
export function expandTilde(input: string, homeDir?: string | null): string {
  const trimmed = input.trim();
  if (!trimmed) return "";
  const home = normalizeHome(homeDir);
  if (trimmed === "~" || trimmed === "~/") return home || "~";
  if (trimmed.startsWith("~/")) return home ? normalizePath(`${home}${trimmed.slice(1)}`) : trimmed;
  return trimmed;
}

/** 复制或交给系统用的真实路径：哨兵映射为真实目录，绝不返回 `/@home` 或废纸篓哨兵。 */
export function realPath(path: string, homeDir?: string | null): string {
  const home = normalizeHome(homeDir);
  if (path === HOME_PATH) return home || "~";
  if (path === TRASH_PATH) return home ? `${home}/.Trash` : "~/.Trash";
  return path;
}

/** 把路径拆成可点击的面包屑；家目录下第一段为 `~`（回到工作台），其他情况第一段是根目录。 */
export function breadcrumbSegments(path: string, homeDir?: string | null): Crumb[] {
  if (path === HOME_PATH) return [{ name: "~", path: HOME_PATH }];
  const home = normalizeHome(homeDir);
  const normalized = normalizePath(path);
  if (home && (normalized === home || normalized.startsWith(`${home}/`))) {
    const crumbs: Crumb[] = [{ name: "~", path: HOME_PATH }];
    if (normalized === home) return crumbs;
    let acc = home;
    for (const part of normalized.slice(home.length + 1).split("/")) {
      acc += `/${part}`;
      crumbs.push({ name: part, path: acc });
    }
    return crumbs;
  }
  const crumbs: Crumb[] = [{ name: "/", path: "/" }];
  if (normalized === "/") return crumbs;
  let acc = "";
  for (const part of normalized.slice(1).split("/")) {
    acc += `/${part}`;
    crumbs.push({ name: part, path: acc });
  }
  return crumbs;
}

/** 上一级目录；根目录返回根目录。 */
export function parentPath(path: string): string {
  const normalized = normalizePath(path);
  if (normalized === "/") return "/";
  const index = normalized.lastIndexOf("/");
  return index <= 0 ? "/" : normalized.slice(0, index);
}
