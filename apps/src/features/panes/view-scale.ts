/** 视图缩放档位：从 0.85 起每档 +0.15，共 5 档线性缩放，默认 1.0。 */
export const VIEW_SCALES = [0.85, 1.0, 1.15, 1.3, 1.45] as const;
/** 默认档位为 1.0（第二档），比最小档大一级。 */
export const DEFAULT_VIEW_SCALE_INDEX = 1;

export function clampViewScaleIndex(index: number): number {
  return Math.min(VIEW_SCALES.length - 1, Math.max(0, index));
}

export function adjustViewScaleIndex(index: number, direction: number): number {
  return clampViewScaleIndex(index + Math.sign(direction));
}

export function viewScaleAt(index: number): number {
  return VIEW_SCALES[clampViewScaleIndex(index)] ?? 1;
}
