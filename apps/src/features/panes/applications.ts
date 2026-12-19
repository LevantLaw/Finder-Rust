// 应用程序视图：合并用户应用与系统应用目录，并按路径去重。
import type { FileEntry } from "../../lib/ipc";

export const APPLICATIONS_PATH = "/Applications";

export function applicationDirs(home: string): string[] {
  const dirs = [APPLICATIONS_PATH];
  const trimmed = home.trim().replace(/\/+$/, "");
  if (trimmed) dirs.push(`${trimmed}/Applications`);
  dirs.push("/System/Applications", "/System/Applications/Utilities");
  return [...new Set(dirs)];
}

export function isAppBundle(entry: { kind: string; name: string }): boolean {
  return entry.kind === "directory" && entry.name.toLowerCase().endsWith(".app");
}

export function mergeApplicationEntries(lists: FileEntry[][]): FileEntry[] {
  const seen = new Set<string>();
  const out: FileEntry[] = [];
  for (const list of lists) {
    for (const entry of list) {
      // 保留应用包和普通文件夹（如 Utilities），只过滤普通文件。
      if (entry.kind !== "directory") continue;
      if (seen.has(entry.path)) continue;
      seen.add(entry.path);
      out.push(entry);
    }
  }
  return out;
}

type ListDirFn = (
  path: string,
  opts?: { offset?: number; limit?: number; requestId?: string },
) => Promise<{ entries: FileEntry[]; total: number; nextOffset?: number | null }>;

async function listAll(listDir: ListDirFn, dir: string, requestId: string): Promise<FileEntry[]> {
  const entries: FileEntry[] = [];
  let offset = 0;
  for (;;) {
    const res = await listDir(dir, { offset, requestId });
    entries.push(...res.entries);
    if (res.nextOffset == null) break;
    offset = res.nextOffset;
  }
  return entries;
}

let applicationRequestSeq = 0;

/**
 * 合并多个应用目录；每个目录返回后立即通过 `onUpdate` 回传当前合并结果，
 * 让首屏不必等待最慢的目录。分页请求共享 requestId，后端可复用目录扫描结果。
 */
export async function listApplications(
  listDir: ListDirFn,
  home: string,
  onUpdate?: (entries: FileEntry[]) => void,
): Promise<FileEntry[]> {
  const dirs = applicationDirs(home);
  const requestBase = `apps-${++applicationRequestSeq}`;
  const lists: FileEntry[][] = dirs.map(() => []);
  await Promise.all(
    dirs.map(async (dir, index) => {
      try {
        const entries = await listAll(listDir, dir, `${requestBase}-${index}`);
        lists[index] = entries;
        onUpdate?.(mergeApplicationEntries(lists));
      } catch {
        // 单个目录不可访问时保留其余目录结果。
      }
    }),
  );
  return mergeApplicationEntries(lists);
}
