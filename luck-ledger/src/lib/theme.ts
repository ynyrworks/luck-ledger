// 佈景：跟隨系統、淺色、深色。實際套用的是 <html data-theme="light|dark">。
import type { ThemePref } from "./types";

export type Theme = "light" | "dark";

export function resolveTheme(pref: ThemePref | string | undefined, systemDark: boolean): Theme {
  if (pref === "light" || pref === "dark") return pref;
  return systemDark ? "dark" : "light";
}

const mq = () => (typeof matchMedia === "function" ? matchMedia("(prefers-color-scheme: dark)") : null);
let current: ThemePref = "system";
let forced: Theme | null = null;
let listening = false;

function paint() {
  const t = forced ?? resolveTheme(current, mq()?.matches ?? true);
  document.documentElement.dataset.theme = t;
  try {
    localStorage.setItem("theme", current);
  } catch {
    /* 沒有 localStorage 時略過 */
  }
}

export function applyTheme(pref: ThemePref) {
  current = pref;
  if (!listening) {
    listening = true;
    mq()?.addEventListener("change", paint);
  }
  paint();
}

/** 測試截圖用：暫時強制佈景（null 取消）。 */
export function forceTheme(t: Theme | null) {
  forced = t;
  paint();
}

/** 啟動時先用上次的選擇上色，避免設定載入前顏色跳一下。 */
export function applySavedTheme() {
  let saved: string | null = null;
  try {
    saved = localStorage.getItem("theme");
  } catch {
    /* 略過 */
  }
  current = saved === "light" || saved === "dark" ? saved : "system";
  paint();
}

// ── 對比計算（WCAG 2.x），供測試檢查佈景顏色 ──
export function luminance(hex: string): number {
  const h = hex.replace("#", "");
  const full = h.length === 3 ? h.split("").map((c) => c + c).join("") : h.slice(0, 6);
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(full.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4)));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

/** 從 app.css 取出某個佈景區塊的顏色變數。 */
export function parseTokens(css: string, theme: Theme): Record<string, string> {
  const m = new RegExp(`\\[data-theme="${theme}"\\]\\s*\\{([^}]*)\\}`).exec(css);
  const out: Record<string, string> = {};
  for (const d of (m?.[1] ?? "").split(";")) {
    const kv = /^\s*(--[\w-]+)\s*:\s*(#[0-9a-fA-F]{3,8})\s*$/.exec(d);
    if (kv) out[kv[1]] = kv[2];
  }
  return out;
}
