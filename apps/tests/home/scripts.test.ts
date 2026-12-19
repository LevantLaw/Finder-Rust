import test from "node:test";
import assert from "node:assert/strict";
import {
  commandsForPath,
  defaultScriptCommand,
  isScriptPath,
  newScriptCommand,
  parseScriptCommands,
  saveScriptCommands,
  serializeScriptCommands,
} from "../../src/features/home/home-scripts.ts";

test("script detection and default commands match original extensions", () => {
  assert.equal(isScriptPath("/a/run.py"), true);
  assert.equal(isScriptPath("/a/run.SH"), true);
  assert.equal(isScriptPath("/a/readme.txt"), false);
  assert.equal(defaultScriptCommand("/a/run.py"), 'python3 "$SCRIPT"');
  assert.equal(defaultScriptCommand("/a/run.command"), '/bin/zsh "$SCRIPT"');
  assert.equal(defaultScriptCommand("/a/run.unknown"), '/bin/sh "$SCRIPT"');
});

test("script commands round trip with PascalCase compatibility and validation", () => {
  const command = newScriptCommand("/Users/me/demo.py", "运行");
  const saved = saveScriptCommands({}, "/Users/me/demo.py/", [command]);
  assert.equal(saved.error, undefined);
  assert.equal(commandsForPath(saved.map, "/Users/me/demo.py").length, 1);
  const raw = serializeScriptCommands(saved.map);
  const stored = JSON.parse(raw);
  assert.equal(stored["/Users/me/demo.py"][0].Name, "运行");
  assert.equal(stored["/Users/me/demo.py"][0].MenuIcon, 0);
  assert.deepEqual(parseScriptCommands(raw), saved.map);

  const badShell = saveScriptCommands({}, "/a.py", [{ ...command, shell: "/bin/fish" }]);
  assert.equal(badShell.error, "invalid_shell");
  const emptyName = saveScriptCommands({}, "/a.py", [{ ...command, name: "  " }]);
  assert.equal(emptyName.error, "invalid_name");
  const duplicate = saveScriptCommands({}, "/a.py", [command, { ...command, id: "other" }]);
  assert.equal(duplicate.error, "duplicate_name");
  const tooMany = saveScriptCommands({}, "/a.py", Array.from({ length: 33 }, (_, i) => ({ ...command, id: `id${i}`, name: `n${i}` })));
  assert.equal(tooMany.error, "too_many");
  const removed = saveScriptCommands(saved.map, "/Users/me/demo.py", []);
  assert.equal(removed.error, undefined);
  assert.equal(commandsForPath(removed.map, "/Users/me/demo.py").length, 0);
});

test("parse script commands tolerates corrupt input and camelCase", () => {
  assert.deepEqual(parseScriptCommands("not json"), {});
  const parsed = parseScriptCommands(
    JSON.stringify({ "/x.sh": [{ id: "1", name: "A", command: "echo hi", shell: "/bin/sh", workingDirectory: "", menuIcon: "start" }] }),
  );
  assert.equal(parsed["/x.sh"]?.[0]?.menuIcon, "start");
});
