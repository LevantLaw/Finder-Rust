/** 字号档位：设置页只提供这 4 档，CSS 通过根元素的 data-font-size 切换。 */
export const FONT_SIZE_TIERS = ["small", "standard", "large", "xlarge"] as const;
export type FontSizeTier = (typeof FONT_SIZE_TIERS)[number];

export const FONT_SIZE_KEY = "font_size_tier";
export const LEGACY_FONT_SIZE_PT_KEY = "font_size_pt";
export const LEGACY_FONT_SIZE_PRESET_KEY = "font_size_preset";
export const FONT_FAMILY_KEY = "font_family";

export const DEFAULT_FONT_SIZE_TIER: FontSizeTier = "standard";
export const DEFAULT_FONT_FAMILY = "system";

export const FONT_SIZE_TIER_LABEL_KEYS: Record<FontSizeTier, string> = {
  small: "settings.font-size-small",
  standard: "settings.font-size-standard",
  large: "settings.font-size-large",
  xlarge: "settings.font-size-xlarge",
};

export const DEFAULT_FONT_STACK = '-apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", sans-serif';

/** 可选字体限定为 macOS 自带、显示可靠的四款。 */
export const FONT_FAMILIES: Record<string, string> = {
  system: DEFAULT_FONT_STACK,
  "pingfang-sc": '"PingFang SC", -apple-system, BlinkMacSystemFont, sans-serif',
  "songti-sc": '"Songti SC", "STSong", serif',
  "kaiti-sc": '"Kaiti SC", "STKaiti", serif',
};

export const FONT_FAMILY_OPTIONS: { value: string; labelKey?: string; label?: string }[] = [
  { value: "system", labelKey: "settings.font-system" },
  { value: "pingfang-sc", label: "PingFang SC" },
  { value: "songti-sc", label: "Songti SC" },
  { value: "kaiti-sc", label: "Kaiti SC" },
];

export function isFontSizeTier(value: string): value is FontSizeTier {
  return (FONT_SIZE_TIERS as readonly string[]).includes(value);
}

export function parseFontSizeTier(raw: string | null | undefined): FontSizeTier | undefined {
  if (!raw) return undefined;
  const value = raw.trim().toLowerCase();
  return isFontSizeTier(value) ? value : undefined;
}

const LEGACY_PRESET_TIERS: Record<string, FontSizeTier> = {
  small: "small",
  standard: "standard",
  large: "large",
};

function tierFromLegacyValue(raw: string | null | undefined): FontSizeTier | undefined {
  if (!raw) return undefined;
  const value = raw.trim().toLowerCase();
  if (!value) return undefined;
  if (isFontSizeTier(value)) return value;
  const preset = LEGACY_PRESET_TIERS[value];
  if (preset) return preset;
  const parsed = Number(value);
  if (!Number.isFinite(parsed)) return undefined;
  if (parsed <= 12) return "small";
  if (parsed <= 14) return "standard";
  if (parsed <= 16) return "large";
  return "xlarge";
}

/** 原有 pt 数值和 small/standard/large 预设统一迁移到新档位。 */
export function migrateFontSizeTier(
  ptRaw: string | null | undefined,
  presetRaw: string | null | undefined,
): FontSizeTier | undefined {
  return tierFromLegacyValue(ptRaw) ?? tierFromLegacyValue(presetRaw);
}
