import { createSignal } from "solid-js";

export type Clipboard = { mode: "copy" | "cut"; paths: string[] };

/** 所有窗格共用的文件剪贴板（相当于系统剪贴板里的文件引用）。 */
export const [clipboard, setClipboard] = createSignal<Clipboard>();
