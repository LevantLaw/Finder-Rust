/** 前进/后退历史：只存已成功打开的目录，后退后再导航会丢弃前进记录。 */

export type History = { entries: string[]; index: number };

export const EMPTY_HISTORY: History = { entries: [], index: -1 };

export function currentEntry(history: History): string | undefined {
  return history.entries[history.index];
}

export function pushHistory(history: History, path: string): History {
  if (currentEntry(history) === path) return history;
  const entries = [...history.entries.slice(0, history.index + 1), path];
  return { entries, index: entries.length - 1 };
}

export function canGoBack(history: History): boolean {
  return history.index > 0;
}

export function canGoForward(history: History): boolean {
  return history.index >= 0 && history.index < history.entries.length - 1;
}

export function goBack(history: History): History {
  return canGoBack(history) ? { ...history, index: history.index - 1 } : history;
}

export function goForward(history: History): History {
  return canGoForward(history) ? { ...history, index: history.index + 1 } : history;
}
