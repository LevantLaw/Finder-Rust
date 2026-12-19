import { getSetting, setSetting, type ColorScheme, type ThemeSettings } from "../../lib/ipc";
import {
  DEFAULT_FONT_FAMILY,
  DEFAULT_FONT_SIZE_TIER,
  DEFAULT_FONT_STACK,
  FONT_FAMILIES,
  FONT_FAMILY_KEY,
  FONT_SIZE_KEY,
  LEGACY_FONT_SIZE_PRESET_KEY,
  LEGACY_FONT_SIZE_PT_KEY,
  migrateFontSizeTier,
  parseFontSizeTier,
  type FontSizeTier,
} from "./font-settings";

let systemThemeListenerBound = false;
let currentColorScheme: ColorScheme = "system";

/** 把主题设置写到根元素的 data 属性上，样式表只读这些变量。 */
export function applyTheme(theme: ThemeSettings): void {
  const root = document.documentElement;
  currentColorScheme = theme.colorScheme;
  // system 模式解析成实际的 light/dark，避免样式变量与系统色关键字各自跟随不同来源。
  root.dataset.colorScheme = effectiveVariant(theme.colorScheme);
  bindSystemThemeListener();
  void refreshUserPreferences();
}

function bindSystemThemeListener() {
  if (systemThemeListenerBound || typeof window === "undefined" || !window.matchMedia) return;
  systemThemeListenerBound = true;
  const query = window.matchMedia("(prefers-color-scheme: dark)");
  query.addEventListener?.("change", () => {
    if (currentColorScheme !== "system") return;
    document.documentElement.dataset.colorScheme = effectiveVariant("system");
  });
}

/** 读取字号档位；原有 font_size_pt / font_size_preset 会迁移为 font_size_tier。 */
export async function loadFontSizeTier(): Promise<FontSizeTier> {
  const stored = await getSetting(FONT_SIZE_KEY).catch(() => null);
  const tier = parseFontSizeTier(stored);
  if (tier) return tier;
  const [legacyPt, legacyPreset] = await Promise.all([
    getSetting(LEGACY_FONT_SIZE_PT_KEY).catch(() => null),
    getSetting(LEGACY_FONT_SIZE_PRESET_KEY).catch(() => null),
  ]);
  const migrated = migrateFontSizeTier(legacyPt, legacyPreset);
  if (migrated) {
    void setSetting(FONT_SIZE_KEY, migrated).catch(() => undefined);
    return migrated;
  }
  return DEFAULT_FONT_SIZE_TIER;
}

/** 切换根元素的字号档位，具体 px 值由 base.css 的四档变量决定。 */
export function applyFontSizeTier(tier: FontSizeTier): void {
  document.documentElement.dataset.fontSize = tier;
}

/** 设置根元素的 --app-font-family，未知值回退到系统默认字体。 */
export function applyFontFamily(family: string | null | undefined): void {
  const key = (family ?? "").trim() || DEFAULT_FONT_FAMILY;
  const stack = FONT_FAMILIES[key] ?? DEFAULT_FONT_STACK;
  document.documentElement.style.setProperty("--app-font-family", stack);
}

export async function refreshUserPreferences(): Promise<void> {
  const [tier, family] = await Promise.all([
    loadFontSizeTier(),
    getSetting(FONT_FAMILY_KEY).catch(() => null),
  ]);
  applyFontSizeTier(tier);
  applyFontFamily(family);
}

function effectiveVariant(scheme: ColorScheme): "light" | "dark" {
  if (scheme === "light" || scheme === "dark") return scheme;
  return typeof window !== "undefined" && window.matchMedia?.("(prefers-color-scheme: dark)").matches
    ? "dark"
    : "light";
}
