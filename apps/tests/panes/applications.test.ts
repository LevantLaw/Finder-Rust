import { test } from "node:test";
import assert from "node:assert/strict";
import {
  applicationDirs,
  listApplications,
  mergeApplicationEntries,
} from "../../src/features/panes/applications.ts";
import type { FileEntry } from "../../src/lib/ipc";

const entry = (path: string, kind: "directory" | "file" = "directory"): FileEntry =>
  ({
    path,
    name: path.split("/").pop() ?? path,
    kind,
    size: 0,
    modifiedMs: 0,
    icon: { variant: "appIcon", path },
  }) as unknown as FileEntry;

test("applicationDirs 合并用户与系统应用目录", () => {
  assert.deepEqual(applicationDirs("/Users/me"), [
    "/Applications",
    "/Users/me/Applications",
    "/System/Applications",
    "/System/Applications/Utilities",
  ]);
  assert.deepEqual(applicationDirs(""), [
    "/Applications",
    "/System/Applications",
    "/System/Applications/Utilities",
  ]);
  assert.deepEqual(applicationDirs("/Users/me/"), applicationDirs("/Users/me"));
});

test("mergeApplicationEntries 保留应用与文件夹并按路径去重", () => {
  const merged = mergeApplicationEntries([
    [
      entry("/Applications/Safari.app"),
      entry("/Applications/Utilities"),
      entry("/Applications/readme.txt", "file"),
    ],
    [
      entry("/Applications/Safari.app"),
      entry("/Applications/Utilities"),
      entry("/System/Applications/Mail.app"),
      entry("/System/Applications/Foo.APP"),
    ],
  ]);
  assert.deepEqual(
    merged.map((item) => item.path),
    [
      "/Applications/Safari.app",
      "/Applications/Utilities",
      "/System/Applications/Mail.app",
      "/System/Applications/Foo.APP",
    ],
  );
});

test("listApplications 分页拉全、忽略失败目录并过滤非目录", async () => {
  const pages: Record<string, FileEntry[][]> = {
    "/Applications": [
      [entry("/Applications/A.app"), entry("/Applications/Folder")],
      [entry("/Applications/B.app")],
    ],
    "/Users/me/Applications": [[entry("/Users/me/Applications/C.app")]],
    "/System/Applications": [[entry("/System/Applications/Mail.app"), entry("/System/Applications/Utilities")]],
    "/System/Applications/Utilities": [[entry("/System/Applications/Utilities/Terminal.app")]],
  };
  const calls: string[] = [];
  const requestIds = new Map<string, Set<string>>();
  const listDir = async (path: string, opts?: { offset?: number; requestId?: string }) => {
    const list = pages[path];
    if (!list) throw new Error("missing");
    calls.push(`${path}@${opts?.offset ?? 0}`);
    if (opts?.requestId) {
      const set = requestIds.get(path) ?? new Set<string>();
      set.add(opts.requestId);
      requestIds.set(path, set);
    }
    const offset = opts?.offset ?? 0;
    const nextOffset = offset + 1 < list.length ? offset + 1 : null;
    return { entries: list[offset]!, total: list.length, nextOffset };
  };
  const result = await listApplications(listDir, "/Users/me");
  assert.deepEqual(
    result.map((item) => item.path),
    [
      "/Applications/A.app",
      "/Applications/Folder",
      "/Applications/B.app",
      "/Users/me/Applications/C.app",
      "/System/Applications/Mail.app",
      "/System/Applications/Utilities",
      "/System/Applications/Utilities/Terminal.app",
    ],
  );
  assert.ok(calls.includes("/Applications@1"));
  // 同一目录的分页共享 requestId，不同目录之间互不相同。
  assert.equal(requestIds.get("/Applications")?.size, 1);
  const uniqueIds = new Set([...requestIds.values()].flatMap((set) => [...set]));
  assert.equal(uniqueIds.size, 4);

  const partial = await listApplications(async (path) => {
    if (path === "/Applications") return { entries: [entry("/Applications/X.app")], total: 1, nextOffset: null };
    throw new Error("no access");
  }, "");
  assert.deepEqual(partial.map((item) => item.path), ["/Applications/X.app"]);
});

test("listApplications 每个目录就绪后立即回调部分结果", async () => {
  const pending = new Map<string, (value: { entries: FileEntry[]; total: number; nextOffset: null }) => void>();
  const listDir = (path: string) =>
    new Promise<{ entries: FileEntry[]; total: number; nextOffset: null }>((resolve) => {
      pending.set(path, resolve);
    });
  const updates: string[][] = [];
  const promise = listApplications(listDir, "/Users/me", (entries) => {
    updates.push(entries.map((item) => item.path));
  });
  await new Promise((resolve) => setTimeout(resolve, 0));
  pending.get("/System/Applications/Utilities")!({
    entries: [entry("/System/Applications/Utilities/Terminal.app")],
    total: 1,
    nextOffset: null,
  });
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.deepEqual(updates.at(-1), ["/System/Applications/Utilities/Terminal.app"]);
  for (const path of pending.keys()) {
    if (path === "/System/Applications/Utilities") continue;
    pending.get(path)!({
      entries: path === "/Applications" ? [entry("/Applications/Safari.app")] : [],
      total: 1,
      nextOffset: null,
    });
  }
  const final = await promise;
  assert.deepEqual(
    final.map((item) => item.path),
    ["/Applications/Safari.app", "/System/Applications/Utilities/Terminal.app"],
  );
});
