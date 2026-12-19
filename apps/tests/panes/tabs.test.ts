import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_START_PATH,
  expandStartPath,
  resolveDefaultStartPath,
} from "../../src/features/panes/tabs.ts";

test("空值默认 ~/Downloads/，~ 开头展开为 home", () => {
  assert.equal(DEFAULT_START_PATH, "~/Downloads/");
  assert.equal(expandStartPath(null, "/Users/me"), "/Users/me/Downloads");
  assert.equal(expandStartPath("   ", "/Users/me"), "/Users/me/Downloads");
  assert.equal(expandStartPath("~/Downloads/", "/Users/me"), "/Users/me/Downloads");
  assert.equal(expandStartPath("~/Documents", "/Users/me"), "/Users/me/Documents");
  assert.equal(expandStartPath("~Documents", "/Users/me"), "/Users/me/Documents");
  assert.equal(expandStartPath("~", "/Users/me"), "/Users/me");
  assert.equal(expandStartPath("/Volumes/Data/", "/Users/me"), "/Volumes/Data");
});

test("目录不存在或检查失败时回退 home", async () => {
  const exists = (target: string) => Promise.resolve(target === "/Users/me/Documents");
  assert.equal(
    await resolveDefaultStartPath("/Users/me/Documents", "/Users/me", exists),
    "/Users/me/Documents",
  );
  assert.equal(await resolveDefaultStartPath("/Users/me/Missing", "/Users/me", exists), "/Users/me");
  assert.equal(
    await resolveDefaultStartPath("", "/Users/me", () => Promise.reject(new Error("boom"))),
    "/Users/me",
  );
  assert.equal(
    await resolveDefaultStartPath(null, "/Users/me", (target) => Promise.resolve(target === "/Users/me/Downloads")),
    "/Users/me/Downloads",
  );
});
