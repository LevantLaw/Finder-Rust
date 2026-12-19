/** 弹窗输入框的提交值：去掉首尾空白，空值返回 null（不提交）。 */
export function promptSubmitValue(raw: string): string | null {
  const value = raw.trim();
  return value.length > 0 ? value : null;
}
