/** omnibox 建议：最近目录、固定目录、命令与搜索入口。 */

export type SuggestionKind = "pin" | "recent" | "command" | "search";

export type Suggestion = {
  kind: SuggestionKind;
  label: string;
  detail?: string;
  value: string;
};

export type OmniboxCommand = { label: string; value: string };

export type OmniboxSources = {
  recent: string[];
  pins: string[];
  commands: OmniboxCommand[];
};

/** 把访问过的目录放到最近列表最前面，去重并截断。 */
export function addRecent(recent: string[], path: string, max = 20): string[] {
  return [path, ...recent.filter((item) => item !== path)].slice(0, max);
}

export function buildSuggestions(input: string, sources: OmniboxSources): Suggestion[] {
  const query = input.trim();
  const lower = query.toLowerCase();
  const matches = (text: string) => lower === "" || text.toLowerCase().includes(lower);

  const seen = new Set<string>();
  const out: Suggestion[] = [];
  const push = (suggestion: Suggestion) => {
    if (seen.has(`${suggestion.kind}:${suggestion.value}`)) return;
    seen.add(`${suggestion.kind}:${suggestion.value}`);
    out.push(suggestion);
  };

  for (const path of sources.pins) {
    if (matches(path)) push({ kind: "pin", label: path, value: path });
  }
  for (const path of sources.recent) {
    if (matches(path)) push({ kind: "recent", label: path, value: path });
  }
  for (const command of sources.commands) {
    if (matches(command.label)) push({ kind: "command", label: command.label, value: command.value });
  }
  if (query) {
    push({
      kind: "search",
      label: query,
      detail: "",
      value: query,
    });
  }
  return out;
}
