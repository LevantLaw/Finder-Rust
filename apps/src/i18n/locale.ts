/** 语言文件结构与解析逻辑（纯函数，方便单测）。 */

export type LocaleFile = {
  id: string;
  nativeName: string;
  culture: string;
  order: number;
  fallback?: string;
  aliases?: string[];
  strings: Record<string, string>;
};

const REGION_ALIASES: Record<string, string> = {
  zh: "zh-CN",
  "zh-tw": "zh-Hant",
  "zh-hk": "zh-Hant",
  "zh-mo": "zh-Hant",
  en: "en",
  fr: "fr",
};

/** 把语言偏好（含 system、culture、别名、父语言）解析成可用的语言 id，未知时回退简体中文。 */
export function resolveLanguage(
  pref: string | null | undefined,
  locales: LocaleFile[],
  systemLanguage?: string,
): string {
  const raw = !pref || pref === "system" ? systemLanguage ?? "zh-CN" : pref;
  const wanted = raw.trim().toLowerCase().replace(/_/g, "-");
  if (!wanted) return "zh-CN";
  const exact = locales.find((l) => l.id.toLowerCase() === wanted);
  if (exact) return exact.id;
  const byCulture = locales.find((l) => l.culture.toLowerCase() === wanted);
  if (byCulture) return byCulture.id;
  const byAlias = locales.find((l) => (l.aliases ?? []).some((a) => a.toLowerCase() === wanted));
  if (byAlias) return byAlias.id;
  const aliasTarget = REGION_ALIASES[wanted];
  if (aliasTarget && locales.some((l) => l.id === aliasTarget)) return aliasTarget;
  const parent = wanted.split("-")[0];
  if (parent) {
    const aliasParent = REGION_ALIASES[parent];
    if (aliasParent && locales.some((l) => l.id === aliasParent)) return aliasParent;
    const byParent = locales.find((l) => l.id.toLowerCase() === parent);
    if (byParent) return byParent.id;
  }
  return "zh-CN";
}

function interpolate(template: string, args: unknown[]): string {
  return template.replace(/\{(\d+)\}/g, (match, index) => {
    const value = args[Number(index)];
    return value === undefined ? match : String(value);
  });
}

/** 查找顺序：当前语言 → fallback → en → zh-CN → 原样返回 key。 */
export function translate(
  locales: LocaleFile[],
  languageId: string,
  key: string,
  args: unknown[] = [],
): string {
  const byId = new Map(locales.map((l) => [l.id, l]));
  const chain: string[] = [];
  const push = (id: string | undefined) => {
    if (id && !chain.includes(id) && byId.has(id)) chain.push(id);
  };
  push(languageId);
  push(byId.get(languageId)?.fallback);
  push("en");
  push("zh-CN");
  for (const id of chain) {
    const value = byId.get(id)?.strings[key];
    if (value !== undefined) return interpolate(value, args);
  }
  return key;
}

/** 语言列表按 order、id 排序。 */
export function sortLocales(locales: LocaleFile[]): LocaleFile[] {
  return [...locales].sort((a, b) => a.order - b.order || a.id.localeCompare(b.id));
}
