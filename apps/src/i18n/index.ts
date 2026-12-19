import { createSignal } from "solid-js";
import { getSetting, setSetting } from "../lib/ipc";
import zhCN from "../../../language/zh-CN.json";
import zhHant from "../../../language/zh-Hant.json";
import en from "../../../language/en.json";
import fr from "../../../language/fr.json";
import { resolveLanguage, sortLocales, translate, type LocaleFile } from "./locale";

export const LANGUAGE_SETTING_KEY = "app_language";
export const FOLLOW_SYSTEM = "system";

export const locales: LocaleFile[] = sortLocales([zhCN, zhHant, en, fr] as LocaleFile[]);

const systemLanguage = typeof navigator !== "undefined" ? navigator.language : "zh-CN";
const [language, setLanguageSignal] = createSignal(resolveLanguage(null, locales, systemLanguage));

export function getLanguage(): string {
  return language();
}

export function setLanguage(pref: string): string {
  const resolved = resolveLanguage(pref, locales, systemLanguage);
  setLanguageSignal(resolved);
  return resolved;
}

export function availableLanguages(): { id: string; nativeName: string }[] {
  return locales.map((l) => ({ id: l.id, nativeName: l.nativeName }));
}

/** 从设置库读取 `app_language`，无效或未设置时跟随系统。 */
export async function initLanguage(): Promise<void> {
  try {
    const saved = await getSetting(LANGUAGE_SETTING_KEY);
    setLanguage(saved ?? FOLLOW_SYSTEM);
  } catch {
    setLanguage(FOLLOW_SYSTEM);
  }
}

/** 保存语言偏好并立即切换界面文案。 */
export async function saveLanguagePreference(pref: string): Promise<void> {
  setLanguage(pref);
  await setSetting(LANGUAGE_SETTING_KEY, pref);
}

export function t(key: string, ...args: unknown[]): string {
  return translate(locales, language(), key, args);
}
