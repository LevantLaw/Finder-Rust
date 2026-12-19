import { createEffect, Show, type Component, type JSX } from "solid-js";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { IconDescriptor } from "../../lib/ipc";
import logoUrl from "../../assets/logo.svg";
import { appIconUrl, ensureAppIcons } from "./app-icon-cache";

export type IconProps = { descriptor: IconDescriptor; size?: number };

// 统一重绘的 24×24 线性功能图标。全部使用圆角描边，与文件类型卡片图标的观感保持一致。
export const GLYPHS: Record<string, string> = {
  grid: "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z",
  list: "M4 6h.01M8 6h12M4 12h.01M8 12h12M4 18h.01M8 18h12",
  settings:
    "M4 6h5M13 6h7M9 6a2 2 0 104 0 2 2 0 10-4 0zM4 12h9M17 12h3M13 12a2 2 0 104 0 2 2 0 10-4 0zM4 18h1M9 18h11M5 18a2 2 0 104 0 2 2 0 10-4 0z",
  "panel-left-open": "M4 4h16a1 1 0 011 1v14a1 1 0 01-1 1H4a1 1 0 01-1-1V5a1 1 0 011-1zM9 4v16M14.5 9.5L12 12l2.5 2.5",
  "panel-left-close": "M4 4h16a1 1 0 011 1v14a1 1 0 01-1 1H4a1 1 0 01-1-1V5a1 1 0 011-1zM9 4v16M12 9.5l2.5 2.5-2.5 2.5",
  tree: "M5 5h5v4H5zM14 10h5v4h-5zM14 16h5v4h-5zM10 7h2v11h2M12 12h2",
  columns: "M4 4h16a1 1 0 011 1v14a1 1 0 01-1 1H4a1 1 0 01-1-1V5a1 1 0 011-1zM9 4v16M15 4v16",
  gallery:
    "M4 5h16a1 1 0 011 1v12a1 1 0 01-1 1H4a1 1 0 01-1-1V6a1 1 0 011-1zM7 16l3.5-4 3 2.5 2.5-3L20 16M8.5 9h.01",
  back: "M19 12H5M11 6l-6 6 6 6",
  forward: "M5 12h14M13 6l6 6-6 6",
  up: "M12 19V5M6 11l6-6 6 6",
  refresh: "M4 12a8 8 0 0113.66-5.66M20 4v4h-4M20 12a8 8 0 01-13.66 5.66M4 20v-4h4",
  "chevron-right": "M9 5l7 7-7 7",
  "chevron-down": "M5 9l7 7 7-7",
  check: "M5 12.5l4.5 4.5L19 7.5",
  close: "M6 6l12 12M18 6L6 18",
  info: "M12 3a9 9 0 100 18 9 9 0 000-18zM12 11v5M12 8h.01",
  // 云盘品牌图标：Lucide 不含品牌标志，保留自绘造型与标志色。
  icloud: "M7 18a4 4 0 01-.6-7.95A5.5 5.5 0 0117.5 8.5 4.5 4.5 0 0117 18H7z",
  onedrive: "M7 18a4 4 0 01-.6-7.95A5.5 5.5 0 0117.5 8.5 4.5 4.5 0 0117 18H7z",
  "google-drive": "M12 3.5L21 19.5H3L12 3.5zM12 9.2L16.3 16.8H7.7L12 9.2z",
  dropbox:
    "M7.5 4L3 7.5l4.5 3.5L12 7.5zM16.5 4L12 7.5l4.5 3.5L21 7.5zM7.5 11.5L3 15l4.5 3.5L12 15zM16.5 11.5L12 15l4.5 3.5L21 15zM9 19.5l3 2 3-2",
  pin: "M8 4h8M10 4v6l-3 3h10l-3-3V4M12 13v7",
  "pin-off": "M8 4h8M10 4v5M6 13h9l-2-2M12 13v7M4 4l16 16",
  eject: "M5 15l7-9 7 9H5zM5 19h14",
  monitor: "M3.5 5h17a1 1 0 011 1v9.5a1 1 0 01-1 1h-17a1 1 0 01-1-1V6a1 1 0 011-1zM8.5 20h7M12 16.5V20",
  "app-window":
    "M4 5.5h16a1.5 1.5 0 011.5 1.5v10a1.5 1.5 0 01-1.5 1.5H4A1.5 1.5 0 012.5 17V7A1.5 1.5 0 014 5.5zM2.5 9.5h19M5.5 7.5h.01M8 7.5h.01",
  "file-text": "M7 3.5h6l4 4v12a1 1 0 01-1 1H7a1 1 0 01-1-1v-15a1 1 0 011-1zM13 3.5v4h4M9.5 12h5M9.5 15.5h5",
  "sort-updown": "M8 4v16M4 8l4-4 4 4M16 20V4M12 16l4 4 4-4",
  preview:
    "M2.5 12s3.5-6 9.5-6 9.5 6 9.5 6-3.5 6-9.5 6-9.5-6-9.5-6zM12 9.5a2.5 2.5 0 100 5 2.5 2.5 0 000-5z",
  rename: "M4 20h4l10.5-10.5a2.12 2.12 0 00-3-3L5 17v3zM14 7l3 3",
  copy: "M9 9h10a1 1 0 011 1v10a1 1 0 01-1 1H9a1 1 0 01-1-1V10a1 1 0 011-1zM5 15H4a1 1 0 01-1-1V4a1 1 0 011-1h10a1 1 0 011 1v1",
  cut: "M6 4l12 14M18 4L6 18M8.5 18a2.5 2.5 0 11-5 0 2.5 2.5 0 015 0zM20.5 18a2.5 2.5 0 11-5 0 2.5 2.5 0 015 0z",
  delete: "M4 7h16M9 7V5h6v2M6 7l1 13h10l1-13M10 11v5M14 11v5",
  paste:
    "M9 4h6v3H9zM8 5H5a1 1 0 00-1 1v14a1 1 0 001 1h14a1 1 0 001-1V6a1 1 0 00-1-1h-3M8 11h8M8 15h5",
  tag: "M3 5a2 2 0 012-2h5l11 11-7 7L3 10V5zM7.5 7.5h.01",
  send: "M21 3L3 10l7 3 3 7 8-17zM10 13l11-10",
  "copy-path":
    "M10 13a5 5 0 007.54.54l3-3a5 5 0 00-7.07-7.07l-1.72 1.71M14 11a5 5 0 00-7.54-.54l-3 3a5 5 0 007.07 7.07l1.71-1.71",
  plus: "M12 5v14M5 12h14",
  folder: "M3 7a2 2 0 012-2h3.5l2 2H19a2 2 0 012 2v8a2 2 0 01-2 2H5a2 2 0 01-2-2V7z",
  open: "M14 4h6v6M20 4l-9 9M10 5H5a1 1 0 00-1 1v13a1 1 0 001 1h13a1 1 0 001-1v-5",
  search: "M10.5 4a6.5 6.5 0 100 13 6.5 6.5 0 000-13zM15.5 15.5L21 21",
  disk: "M5 4h14a2 2 0 012 2v4H3V6a2 2 0 012-2zM3 14h18v4a2 2 0 01-2 2H5a2 2 0 01-2-2v-4zM7 8h.01M7 17h.01M11 8h5M11 17h5",
  file: "M7 3h7l4 4v14H7zM14 3v4h4",
  locate: "M12 3v3M12 18v3M3 12h3M18 12h3M12 7a5 5 0 100 10 5 5 0 000-10zM12 10a2 2 0 100 4 2 2 0 000-4z",
  eye: "M2.5 12s3.5-6 9.5-6 9.5 6 9.5 6-3.5 6-9.5 6-9.5-6-9.5-6zM12 9.5a2.5 2.5 0 100 5 2.5 2.5 0 000-5z",
};

// 侧栏图标内联自 Lucide（ISC License，https://lucide.dev，部分源自 Feather，MIT）。
// 每个条目是 Lucide 图标各图元的 path 数据；24×24 网格、线性描边、圆角端点。
export const LUCIDE_GLYPHS: Record<string, string[]> = {
  home: [
    "M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8",
    "M3 10a2 2 0 0 1 .709-1.528l7-6a2 2 0 0 1 2.582 0l7 6A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
  ],
  "app-window": [
    "M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z",
    "M14 4v4",
    "M18 4v4",
    "M2 8h20",
  ],
  monitor: [
    "M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z",
    "M8 21h8",
    "M12 17v4",
  ],
  "file-text": [
    "M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z",
    "M14 2v5a1 1 0 0 0 1 1h5",
    "M10 9H8",
    "M16 13H8",
    "M16 17H8",
  ],
  download: ["M12 15V3", "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4", "m7 10 5 5 5-5"],
  image: [
    "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z",
    "M9 7a2 2 0 1 0 0 4 2 2 0 0 0 0-4z",
    "m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21",
  ],
  music: [
    "M21 16V3a1 1 0 0 0-1.28-.96l-10 2.917a1 1 0 0 0-.72.96V19",
    "M18 13a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
    "M6 16a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
  ],
  film: [
    "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z",
    "M7 3v18",
    "M3 7.5h4",
    "M3 12h18",
    "M3 16.5h4",
    "M17 3v18",
    "M17 7.5h4",
    "M17 16.5h4",
  ],
  trash: [
    "M10 11v6",
    "M14 11v6",
    "M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6",
    "M3 6h18",
    "M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2",
  ],
  "layout-dashboard": [
    "M4 3h5a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z",
    "M15 3h5a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z",
    "M15 12h5a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1z",
    "M4 16h5a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-3a1 1 0 0 1 1-1z",
  ],
  network: [
    "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20z",
    "M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20",
    "M2 12h20",
  ],
  "hard-drive": [
    "M10 16h.01",
    "M2.212 11.577a2 2 0 0 0-.212.896V18a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-5.527a2 2 0 0 0-.212-.896L18.55 5.11A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z",
    "M21.946 12.013H2.054",
    "M6 16h.01",
  ],
  "external-drive": [
    "M10 16h.01",
    "M2.212 11.577a2 2 0 0 0-.212.896V18a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-5.527a2 2 0 0 0-.212-.896L18.55 5.11A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z",
    "M21.946 12.013H2.054",
    "M6 16h.01",
  ],
  "disk-image": [
    "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20z",
    "M6 12c0-1.7.7-3.2 1.8-4.2",
    "M12 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4z",
    "M18 12c0 1.7-.7 3.2-1.8 4.2",
  ],
  cloud: ["M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9"],
};

// 云盘服务使用标志色区分；其余 glyph 一律 currentColor，跟随浅色/深色主题。
// 填充型图标（如 iCloud 蓝云、Google Drive 三角环）直接实心填充，不描边。
const GLYPH_COLORS: Record<string, string> = {
  icloud: "#0A84FF",
  onedrive: "#0078D4",
  "google-drive": "#4285F4",
  dropbox: "#0061FF",
};
const GLYPH_FILLED = new Set(["icloud", "google-drive"]);

function CardShell(props: { bg: string; border: string; children?: JSX.Element }) {
  return (
    <>
      <rect x="3" y="3.4" width="26" height="26" rx="7.5" fill="#0B1220" opacity="0.06" />
      <rect x="2.5" y="2.5" width="27" height="27" rx="7.5" fill={props.bg} stroke={props.border} stroke-width="0.8" />
      <rect x="3.2" y="3.2" width="25.6" height="11.5" rx="6.8" fill="#fff" opacity="0.3" />
      {props.children}
    </>
  );
}

function Badge(props: { text: string; bg: string }) {
  const fontSize = () =>
    props.text.length <= 1 ? 6.2 : props.text.length === 2 ? 5.8 : props.text.length === 3 ? 5.1 : 4.5;
  const width = () => Math.max(9, 4 + props.text.length * fontSize() * 0.62);
  const x = () => 28.5 - width();
  return (
    <>
      <rect x={x()} y="22.6" width={width()} height="6.8" rx="3.4" fill={props.bg} />
      <text
        x={x() + width() / 2}
        y="26.05"
        text-anchor="middle"
        dominant-baseline="central"
        font-family="'SF Pro Text','Segoe UI',-apple-system,sans-serif"
        font-size={`${fontSize()}`}
        font-weight="700"
        fill="#fff"
        letter-spacing="0.15"
      >
        {props.text}
      </text>
    </>
  );
}

function Page(props: { accent: string; children?: JSX.Element }) {
  return (
    <>
      <path
        d="M10 6h7.5l4.5 4.5v9.5a2 2 0 01-2 2H10a2 2 0 01-2-2V8a2 2 0 012-2z"
        fill={props.accent}
        fill-opacity="0.12"
        stroke={props.accent}
        stroke-width="1.6"
        stroke-linejoin="round"
      />
      <path
        d="M17.5 6v4.5H22"
        fill="none"
        stroke={props.accent}
        stroke-width="1.6"
        stroke-linejoin="round"
      />
      {props.children}
    </>
  );
}

// 微软 Fluent Emoji Flat 版本（MIT），仅替换填充色，保持三套书本造型一致。
function Book(props: { cover: string; spine: string; base: string }) {
  return (
    <g transform="translate(3.6 3.3) scale(0.62)">
      <path d="M8 26H27V4C27 2.89543 26.1046 2 25 2H8V26Z" fill={props.cover} />
      <path d="M6 27H27V29H6V27Z" fill="#D3D3D3" />
      <path
        d="M6.5 2C5.67157 2 5 2.67157 5 3.5V28H6C6 27.4477 6.44772 27 7 27H8V2H6.5Z"
        fill={props.spine}
      />
      <path
        d="M6.5 26C5.67157 26 5 26.6716 5 27.5V28.5C5 29.3284 5.67157 30 6.5 30H25.5C26.1531 30 26.7087 29.5826 26.9146 29H7C6.44772 29 6 28.5523 6 28C6 27.4477 6.44772 27 7 27H27V26H6.5Z"
        fill={props.base}
      />
    </g>
  );
}

function FileTypeContent(props: { typeKey: string }): JSX.Element {
  switch (props.typeKey) {
    case "image":
      return (
        <CardShell bg="#FFF6EC" border="#FED7AA">
          <rect
            x="7"
            y="8.5"
            width="18"
            height="13"
            rx="3"
            fill="#EA580C"
            fill-opacity="0.14"
            stroke="#EA580C"
            stroke-width="1.6"
          />
          <circle cx="11.5" cy="12.5" r="1.8" fill="#EA580C" />
          <path
            d="M8.5 19.5l4-4.2 3 2.8 2.5-2.3 4 3.7"
            fill="none"
            stroke="#EA580C"
            stroke-width="1.6"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <Badge text="IMG" bg="#C2410C" />
        </CardShell>
      );
    case "video":
      return (
        <CardShell bg="#F5F2FF" border="#DDD6FE">
          <rect
            x="6.5"
            y="8"
            width="19"
            height="13.5"
            rx="3.5"
            fill="#7C3AED"
            fill-opacity="0.14"
            stroke="#7C3AED"
            stroke-width="1.6"
          />
          <path d="M14 11.5l5 3.25-5 3.25z" fill="#7C3AED" />
          <Badge text="VID" bg="#6D28D9" />
        </CardShell>
      );
    case "audio":
      return (
        <CardShell bg="#FFF1F7" border="#FBCFE8">
          <path
            d="M9.5 13v3.5M12.5 10.5v8M15.5 8.5v11M18.5 10.5v8M21.5 13v3.5"
            fill="none"
            stroke="#DB2777"
            stroke-width="2.2"
            stroke-linecap="round"
          />
          <Badge text="AUD" bg="#BE185D" />
        </CardShell>
      );
    case "pdf":
      return (
        <CardShell bg="#FFF2F2" border="#FECACA">
          <Page accent="#DC2626">
            <path
              d="M11.5 13.5h7M11.5 17h5"
              fill="none"
              stroke="#DC2626"
              stroke-width="1.6"
              stroke-linecap="round"
              opacity="0.55"
            />
          </Page>
          <Badge text="PDF" bg="#DC2626" />
        </CardShell>
      );
    case "doc":
      return (
        <CardShell bg="#EFF8FF" border="#BAE6FD">
          <Book cover="#00A6ED" spine="#0074BA" base="#0074BA" />
          <Badge text="W" bg="#0369A1" />
        </CardShell>
      );
    case "sheet":
      return (
        <CardShell bg="#F2FCEB" border="#C8EFB0">
          <Book cover="#86D72F" spine="#44911B" base="#008463" />
          <Badge text="X" bg="#15803D" />
        </CardShell>
      );
    case "slide":
      return (
        <CardShell bg="#FFF3EC" border="#FED7AA">
          <Book cover="#FF6723" spine="#990838" base="#990838" />
          <Badge text="P" bg="#C2410C" />
        </CardShell>
      );
    case "text":
      return (
        <CardShell bg="#F8FAFC" border="#E2E8F0">
          <Page accent="#64748B">
            <path
              d="M11.5 13h7M11.5 16h7M11.5 19h4.5"
              fill="none"
              stroke="#64748B"
              stroke-width="1.6"
              stroke-linecap="round"
              opacity="0.55"
            />
          </Page>
          <Badge text="TXT" bg="#475569" />
        </CardShell>
      );
    case "markdown":
      return (
        <CardShell bg="#EEF2FF" border="#C7D2FE">
          <Page accent="#4F46E5">
            <path
              d="M11.5 12.5h6.5M11.5 16h4.5M11.5 19h3.5M19 13.5v5M17.5 17l1.5 1.5 1.5-1.5"
              fill="none"
              stroke="#4F46E5"
              stroke-width="1.6"
              stroke-linecap="round"
              stroke-linejoin="round"
              opacity="0.6"
            />
          </Page>
          <Badge text="MD" bg="#4338CA" />
        </CardShell>
      );
    case "code":
      return (
        <CardShell bg="#ECFEFF" border="#A5F3FC">
          <path
            d="M12 10.5L7.5 15l4.5 4.5M20 10.5l4.5 4.5-4.5 4.5M17.5 9l-3 12"
            fill="none"
            stroke="#0891B2"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <Badge text="</>" bg="#0E7490" />
        </CardShell>
      );
    case "archive":
      return (
        <CardShell bg="#FFFBEB" border="#FDE68A">
          <rect
            x="7.5"
            y="8"
            width="17"
            height="4.5"
            rx="1.6"
            fill="#D97706"
            fill-opacity="0.18"
            stroke="#D97706"
            stroke-width="1.6"
          />
          <rect
            x="8.5"
            y="12.5"
            width="15"
            height="9"
            rx="2.2"
            fill="#D97706"
            fill-opacity="0.1"
            stroke="#D97706"
            stroke-width="1.6"
          />
          <path
            d="M16 9.5v11.5"
            fill="none"
            stroke="#D97706"
            stroke-width="1.6"
            stroke-linecap="round"
            stroke-dasharray="2 2"
          />
          <rect x="14.7" y="13.5" width="2.6" height="3.4" rx="1.2" fill="#D97706" />
          <Badge text="ZIP" bg="#B45309" />
        </CardShell>
      );
    case "disk-image":
      return (
        <CardShell bg="#EFF6FF" border="#BFDBFE">
          <circle
            cx="16"
            cy="13.5"
            r="7.5"
            fill="#2563EB"
            fill-opacity="0.12"
            stroke="#2563EB"
            stroke-width="1.8"
          />
          <circle
            cx="16"
            cy="13.5"
            r="2.4"
            fill="#2563EB"
            fill-opacity="0.25"
            stroke="#2563EB"
            stroke-width="1.6"
          />
          <path
            d="M10.7 10.8a6.2 6.2 0 014.5-2.6"
            fill="none"
            stroke="#2563EB"
            stroke-width="1.5"
            stroke-linecap="round"
            opacity="0.55"
          />
          <Badge text="DMG" bg="#2563EB" />
        </CardShell>
      );
    case "font":
      return (
        <CardShell bg="#FAFAF9" border="#E7E5E4">
          <text
            x="16"
            y="16.5"
            text-anchor="middle"
            dominant-baseline="central"
            font-family="Georgia,'Times New Roman',serif"
            font-size="14"
            font-weight="700"
            fill="#57534E"
          >
            Aa
          </text>
        </CardShell>
      );
    case "executable":
      return (
        <CardShell bg="#F8FAFC" border="#CBD5E1">
          <rect
            x="7"
            y="8"
            width="18"
            height="13"
            rx="3"
            fill="#334155"
            fill-opacity="0.12"
            stroke="#334155"
            stroke-width="1.6"
          />
          <path
            d="M11 12l3 2.5-3 2.5M15.5 17h4"
            fill="none"
            stroke="#334155"
            stroke-width="1.8"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <Badge text="EXE" bg="#334155" />
        </CardShell>
      );
    default:
      return (
        <CardShell bg="#F8FAFC" border="#E2E8F0">
          <Page accent="#64748B">
            <path
              d="M11.5 13h7M11.5 16h7M11.5 19h4.5"
              fill="none"
              stroke="#64748B"
              stroke-width="1.6"
              stroke-linecap="round"
              opacity="0.55"
            />
          </Page>
        </CardShell>
      );
  }
}

function FileTypeIcon(props: { typeKey: string; size: number }) {
  return (
    <svg class="icon" width={props.size} height={props.size} viewBox="0 0 32 32" aria-hidden="true" data-key={props.typeKey}>
      <FileTypeContent typeKey={props.typeKey} />
    </svg>
  );
}

// 文件夹兜底图标：中性描边造型，不再使用蓝色默认样式，避免与原生图标切换时闪色。
function FolderIcon(props: { size: number }) {
  return (
    <svg
      class="icon"
      width={props.size}
      height={props.size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.8"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
      data-key="folder"
    >
      <path d={GLYPHS.folder} />
    </svg>
  );
}

function AppIconFallback(props: { size: number }) {
  return <img class="icon" width={props.size} height={props.size} src={logoUrl} alt="" data-key="app" />;
}

function AppIcon(props: { size: number; path: string }) {
  createEffect(() => ensureAppIcons([props.path]));
  const url = () => appIconUrl(props.path);
  return (
    <Show when={url()} fallback={<AppIconFallback size={props.size} />}>
      {(src) => (
        <img class="icon app-icon-img" width={props.size} height={props.size} src={src()} alt="" />
      )}
    </Show>
  );
}

function CompositeIcon(props: { descriptor: Extract<IconDescriptor, { variant: "composite" }>; size: number }) {
  const base = () => props.descriptor.base;
  return (
    <span class="icon-composite" style={{ width: `${props.size}px`, height: `${props.size}px` }}>
      {renderIcon(base(), props.size)}
      <span class="icon-badge">{props.descriptor.badge.slice(0, 2)}</span>
    </span>
  );
}

function renderIcon(descriptor: IconDescriptor, size: number) {
  switch (descriptor.variant) {
    case "glyph": {
      const lucide = LUCIDE_GLYPHS[descriptor.name];
      const path = GLYPHS[descriptor.name] ?? "M7 3h7l4 4v14H7zM14 3v4h4";
      const color = GLYPH_COLORS[descriptor.name];
      const filled = GLYPH_FILLED.has(descriptor.name);
      return (
        <svg
          class="icon"
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill={filled ? color : "none"}
          stroke={filled ? "none" : (color ?? "currentColor")}
          stroke-width="1.8"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
          data-glyph={descriptor.name}
        >
          {lucide ? (
            lucide.map((d) => <path d={d} />)
          ) : (
            <path d={path} fill-rule={filled ? "evenodd" : undefined} />
          )}
        </svg>
      );
    }
    case "fileType":
      return <FileTypeIcon typeKey={descriptor.key} size={size} />;
    case "composite":
      return <CompositeIcon descriptor={descriptor} size={size} />;
    case "folder":
      if (descriptor.style === "default") return <FolderIcon size={size} />;
      return <img class="icon" width={size} height={size} src={convertFileSrc(descriptor.cover ?? descriptor.style)} alt="" />;
    case "appIcon":
      return <AppIcon size={size} path={descriptor.path} />;
    case "thumbnail":
      return (
        <img
          class="icon"
          width={size}
          height={size}
          style={{ "object-fit": descriptor.fit === "cover" ? "cover" : "contain" }}
          src={convertFileSrc(descriptor.path)}
          alt=""
        />
      );
  }
}

/**
 * 全仓唯一图标入口。分支只允许发生在 descriptor.variant 上：
 * 矢量 variant 一律内联 SVG，位图 variant 一律显示 Rust/Swift 生成的结果。
 */
export const Icon: Component<IconProps> = (props) => {
  const size = () => props.size ?? 16;
  return renderIcon(props.descriptor, size());
};
