// 把分享卡片畫在 Canvas 上（直式 1080×1920、橫式 1200×675）。預覽和存出來的圖是同一張 Canvas 的輸出。
// 顏色照 app.css 的兩套佈景（改佈景顏色時這裡要一起改）；底紋照各遊戲頁首的純 CSS 圖樣，不用任何遊戲圖像。
// 字型只用 Windows 內建的（微軟正黑體、Bahnschrift、Segoe UI），沒有另外安裝字型也能正常顯示中文。
import { SIZES, type CardData, type CardFace, type CardTheme, type Layout } from "./sharecard";
import { fmtInt } from "./format";

export const FONT = `"Microsoft JhengHei UI", "Microsoft JhengHei", "PingFang TC", "Noto Sans CJK TC", "Segoe UI", sans-serif`;
export const NUM = `"Bahnschrift", "Segoe UI", ${FONT}`;
export const PROJECT_LABEL = "github.com/ynyrworks/luck-ledger";

interface Pal {
  bg: string; panel: string; panel2: string; line: string; text: string; dim: string; faint: string;
  gold: string; goldFill: string; ok: string; okFill: string; warn: string; danger: string; dangerFill: string; accent: string;
  games: Record<string, string>;
}
const PAL: Record<CardTheme, Pal> = {
  dark: {
    bg: "#0f1115", panel: "#171a21", panel2: "#1e222b", line: "#2b303b", text: "#e9ecf2", dim: "#a7aebb", faint: "#8891a0",
    gold: "#ffbe55", goldFill: "#f2ad3d", ok: "#45c48d", okFill: "#3fba86", warn: "#f0a640", danger: "#f47c7c", dangerFill: "#ea6464", accent: "#8fb0ff",
    games: { endfield: "#f2c230", zzz: "#ff8a3d", hsr: "#86a8ff", silverpalace: "#c8cfdc", genshin: "#4fd1c5", wuwa: "#c49bff", arknights: "#ff7a7a", nte: "#9be15d", arknights_yostar: "#f48fb1", promilia: "#59b7ff" },
  },
  light: {
    bg: "#f3efe6", panel: "#fffdf9", panel2: "#f6f1e7", line: "#ddd5c5", text: "#22252b", dim: "#555b68", faint: "#666c79",
    gold: "#8a5800", goldFill: "#b47800", ok: "#156f46", okFill: "#2b9467", warn: "#8a5100", danger: "#b8322b", dangerFill: "#d24a42", accent: "#2a55c8",
    games: { endfield: "#a67a00", zzz: "#c8500f", hsr: "#3a63cf", silverpalace: "#687084", genshin: "#0f7a72", wuwa: "#7a4fc4", arknights: "#b8352f", nte: "#4a7a12", arknights_yostar: "#b0305f", promilia: "#0f6aa8" },
  },
};

export type Images = Map<string, HTMLImageElement | null>;
type Ctx = CanvasRenderingContext2D;
type Measure = (text: string) => number;

// ───────── 排字（純函式，有單元測試） ─────────

/** 從 size 往下縮到放得進 maxW（不小於 min）。 */
export function fitSize(measureAt: (text: string, size: number) => number, text: string, maxW: number, size: number, min: number): number {
  let s = size;
  while (s > min && measureAt(text, s) > maxW) s -= 2;
  return Math.max(s, min);
}

/** 放不下就截斷加「…」（以字為單位，不會切壞表情符號或罕用字）。 */
export function ellipsize(measure: Measure, text: string, maxW: number): string {
  if (measure(text) <= maxW) return text;
  const ch = Array.from(text);
  while (ch.length > 1 && measure(ch.join("") + "…") > maxW) ch.pop();
  return ch.join("").trimEnd() + "…";
}

/** 依寬度斷行（中文逐字、英文優先在空白斷），最多 maxLines 行，最後一行放不下就加「…」。 */
export function wrapLines(measure: Measure, text: string, maxW: number, maxLines: number): string[] {
  const chars = Array.from(text);
  const lines: string[] = [];
  let i = 0;
  while (i < chars.length && lines.length < maxLines) {
    if (lines.length === maxLines - 1) {
      lines.push(ellipsize(measure, chars.slice(i).join("").trimStart(), maxW));
      break;
    }
    let j = i;
    while (j < chars.length && measure(chars.slice(i, j + 1).join("")) <= maxW) j++;
    if (j === i) j = i + 1;
    if (j < chars.length) {
      // 優先在全形冒號、空白後斷
      const seg = chars.slice(i, j);
      const open = seg.lastIndexOf("（");
      const k = Math.max(seg.lastIndexOf("："), seg.lastIndexOf(" "));
      if (open > 0 && open >= seg.length - 8) j = i + open;
      else if (k > 0 && k >= seg.length - 6) j = i + k + 1;
    }
    lines.push(chars.slice(i, j).join("").trim());
    i = j;
  }
  return lines.filter((l) => l.length);
}

// ───────── 畫圖工具 ─────────

function rgba(hex: string, a: number): string {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
}

function font(ctx: Ctx, size: number, weight = 400, family = FONT) {
  ctx.font = `${weight} ${size}px ${family}`;
}
const measurer = (ctx: Ctx, weight: number, family = FONT) => (t: string, s: number) => {
  font(ctx, s, weight, family);
  return ctx.measureText(t).width;
};

function text(ctx: Ctx, t: string, x: number, y: number, size: number, color: string, opts: { weight?: number; align?: CanvasTextAlign; family?: string; maxW?: number } = {}) {
  font(ctx, size, opts.weight ?? 400, opts.family);
  ctx.fillStyle = color;
  ctx.textAlign = opts.align ?? "left";
  ctx.textBaseline = "alphabetic";
  const s = opts.maxW ? ellipsize((v) => ctx.measureText(v).width, t, opts.maxW) : t;
  ctx.fillText(s, x, y);
  return ctx.measureText(s).width;
}

function panel(ctx: Ctx, x: number, y: number, w: number, h: number, r: number, P: Pal, fill = P.panel) {
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, r);
  ctx.fillStyle = fill;
  ctx.fill();
  ctx.lineWidth = 2;
  ctx.strokeStyle = P.line;
  ctx.stroke();
}

function gradeColor(key: string, P: Pal): string {
  return ({ g7: P.gold, g6: P.ok, g5: P.ok, g4: P.text, g3: P.warn, g2: P.danger, g1: P.danger } as Record<string, string>)[key] ?? P.dim;
}

/** 可重現的亂數（星點底紋每次都一樣）。 */
function rng(seed: number) {
  return () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 4294967296);
}

function hatch(ctx: Ctx, w: number, h: number, deg: number, gap: number, lw: number, color: string) {
  const d = Math.hypot(w, h) / 2 + gap;
  ctx.save();
  ctx.translate(w / 2, h / 2);
  ctx.rotate((deg * Math.PI) / 180);
  ctx.strokeStyle = color;
  ctx.lineWidth = lw;
  ctx.beginPath();
  for (let x = -d; x < d; x += gap) {
    ctx.moveTo(x, -d);
    ctx.lineTo(x, d);
  }
  ctx.stroke();
  ctx.restore();
}

function dots(ctx: Ctx, w: number, h: number, gap: number, r: number, color: string, ox = 0, oy = 0) {
  ctx.fillStyle = color;
  ctx.beginPath();
  for (let y = oy; y < h + gap; y += gap) for (let x = ox; x < w + gap; x += gap) {
    ctx.moveTo(x + r, y);
    ctx.arc(x, y, r, 0, Math.PI * 2);
  }
  ctx.fill();
}

/** 各遊戲的底紋（照 app.css 的 .atmo）。 */
function pattern(ctx: Ctx, game: string, w: number, h: number, c: string, u: number) {
  switch (game) {
    case "endfield": return hatch(ctx, w, h, 45, 13 * u, 2 * u, c);
    case "zzz": return dots(ctx, w, h, 11 * u, 1.6 * u, c);
    case "hsr": {
      const r = rng(7);
      ctx.fillStyle = c;
      for (let i = 0; i < 220; i++) {
        ctx.beginPath();
        ctx.arc(r() * w, r() * h, (0.5 + r() * 1.2) * u, 0, Math.PI * 2);
        ctx.fill();
      }
      return;
    }
    case "genshin": hatch(ctx, w, h, 45, 14 * u, u, c); return hatch(ctx, w, h, -45, 14 * u, u, c);
    case "wuwa": return hatch(ctx, w, h, 90, 9 * u, u, c);
    case "arknights": hatch(ctx, w, h, 0, 16 * u, u, c); return hatch(ctx, w, h, 90, 16 * u, u, c);
    case "nte": dots(ctx, w, h, 18 * u, 2 * u, c); return dots(ctx, w, h, 18 * u, 2 * u, c, 9 * u, 9 * u);
    case "arknights_yostar": hatch(ctx, w, h, 30, 16 * u, u, c); return hatch(ctx, w, h, -30, 16 * u, u, c);
    case "promilia": dots(ctx, w, h, 22 * u, 1.3 * u, c); return dots(ctx, w, h, 22 * u, u, c, 11 * u, 7 * u);
    case "silverpalace": {
      ctx.strokeStyle = c;
      ctx.lineWidth = u;
      for (let r = 17 * u; r < Math.hypot(w, h); r += 18 * u) {
        ctx.beginPath();
        ctx.arc(w, 0, r, 0, Math.PI * 2);
        ctx.stroke();
      }
      return;
    }
    default: return dots(ctx, w, h, 16 * u, 1.4 * u, c);
  }
}

function background(ctx: Ctx, w: number, h: number, P: Pal, gc: string, game: string, theme: CardTheme, u: number) {
  ctx.fillStyle = P.bg;
  ctx.fillRect(0, 0, w, h);
  const g = ctx.createRadialGradient(w * 0.12, 0, 0, w * 0.12, 0, Math.max(w, h) * 0.95);
  g.addColorStop(0, rgba(gc, theme === "dark" ? 0.3 : 0.2));
  g.addColorStop(1, rgba(gc, 0));
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, w, h);
  // 底紋畫在另一張畫布，再用漸層遮罩讓它只出現在右上方
  const off = document.createElement("canvas");
  off.width = w;
  off.height = h;
  const o = off.getContext("2d");
  if (!o) return;
  pattern(o, game, w, h, rgba(gc, theme === "dark" ? 0.3 : 0.26), u);
  o.globalCompositeOperation = "destination-in";
  const m = o.createLinearGradient(w, 0, w * 0.2, h * 0.75);
  m.addColorStop(0, "rgba(0,0,0,1)");
  m.addColorStop(1, "rgba(0,0,0,0)");
  o.fillStyle = m;
  o.fillRect(0, 0, w, h);
  ctx.drawImage(off, 0, 0);
}

function badge(ctx: Ctx, c: CardData, x: number, y: number, s: number, P: Pal, gc: string, theme: CardTheme) {
  ctx.beginPath();
  ctx.roundRect(x, y, s, s, s * 0.25);
  ctx.fillStyle = gc;
  ctx.fill();
  font(ctx, Math.round(s * 0.54), 700);
  ctx.fillStyle = theme === "dark" ? P.bg : "#ffffff";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(c.badge, x + s / 2, y + s / 2 + s * 0.03);
  ctx.textBaseline = "alphabetic";
}

/** 遊戲名（放不下就縮小，再放不下就兩行）與副標（暱稱、期間）。回傳佔用到的底部 y。 */
function title(ctx: Ctx, c: CardData, x: number, top: number, maxW: number, big: number, min: number, subSize: number, P: Pal): number {
  const m = measurer(ctx, 700);
  let size = fitSize(m, c.gameName, maxW, big, min);
  let lines = [c.gameName];
  if (m(c.gameName, size) > maxW) {
    size = min;
    lines = wrapLines((t) => m(t, size), c.gameName, maxW, 2);
  }
  let y = top + size * 0.92;
  for (const l of lines) {
    text(ctx, l, x, y, size, P.text, { weight: 700, maxW });
    y += size * 1.2;
  }
  // 暱稱太長時只截暱稱，統計期間保留完整
  const sy = y - size * 1.2 + subSize * 1.75;
  font(ctx, subSize, 400);
  const mw = (t: string) => ctx.measureText(t).width;
  const tail = c.period ? (c.who ? "・" : "") + c.period : "";
  const who = c.who ? ellipsize(mw, c.who, Math.max(subSize * 2, maxW - mw(tail))) : "";
  text(ctx, who + tail || "抽卡成績單", x, sy, subSize, P.dim, { maxW });
  return sy;
}

function luckBar(ctx: Ctx, x: number, y: number, w: number, h: number, luck: number, P: Pal, labelSize: number) {
  const g = ctx.createLinearGradient(x, 0, x + w, 0);
  g.addColorStop(0, P.dangerFill);
  g.addColorStop(0.35, P.warn);
  g.addColorStop(0.5, P.faint);
  g.addColorStop(0.7, P.okFill);
  g.addColorStop(1, P.accent);
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, h / 2);
  ctx.fillStyle = g;
  ctx.fill();
  const mx = x + (w * Math.max(0, Math.min(100, luck))) / 100;
  const mw = h * 0.7;
  const mh = h * 2.6;
  ctx.beginPath();
  ctx.roundRect(mx - mw / 2, y + h / 2 - mh / 2, mw, mh, mw / 2);
  ctx.fillStyle = P.text;
  ctx.lineWidth = h * 0.35;
  ctx.strokeStyle = P.panel;
  ctx.stroke();
  ctx.fill();
  font(ctx, labelSize, 700);
  ctx.textBaseline = "middle";
  ctx.textAlign = "right";
  ctx.fillStyle = P.danger;
  ctx.fillText("非", x - labelSize * 0.7, y + h / 2);
  ctx.textAlign = "left";
  ctx.fillStyle = P.ok;
  ctx.fillText("歐", x + w + labelSize * 0.7, y + h / 2);
  ctx.textBaseline = "alphabetic";
}

/** 評價區塊。 */
function gradeBlock(ctx: Ctx, c: CardData, x: number, y: number, w: number, h: number, P: Pal, s: { kicker: number; big: number; min: number; note: number; bar: number }) {
  panel(ctx, x, y, w, h, s.kicker * 1.15, P);
  const col = gradeColor(c.grade.key, P);
  const tint = ctx.createLinearGradient(x, y, x + w, y + h);
  tint.addColorStop(0, rgba(col.startsWith("#") ? col : P.dim, 0.14));
  tint.addColorStop(1, rgba(col.startsWith("#") ? col : P.dim, 0));
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, s.kicker * 1.15);
  ctx.fillStyle = tint;
  ctx.fill();
  const cx = x + w / 2;
  const ky = y + s.kicker * 2.1;
  text(ctx, "運氣評價", cx, ky, s.kicker, P.dim, { align: "center", weight: 600 });
  const rated = c.grade.luck !== null;
  // 大字放在小標與評價條（或說明）之間的空間正中央，不會壓到上下
  const noteY = y + h - s.note * (rated ? 1.3 : 1.6);
  const top = ky + s.kicker * 0.55;
  const bottom = rated ? noteY - s.note * 1.5 - s.bar * 3.2 : noteY - s.note * 1.6;
  const big = Math.min(fitSize(measurer(ctx, 800), c.grade.label, w - s.kicker * 3, rated ? s.big : s.big * 0.8, s.min), (bottom - top) / 1.02);
  font(ctx, big, 800);
  ctx.fillStyle = col;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(c.grade.label, cx, (top + bottom) / 2);
  ctx.textBaseline = "alphabetic";
  if (rated) {
    const bw = w - s.bar * 14;
    luckBar(ctx, x + (w - bw) / 2, bottom + s.bar * 0.9, bw, s.bar, c.grade.luck ?? 50, P, s.note);
    const note = [`百分位 ${Math.round(c.grade.luck ?? 0)}`, c.grade.note].filter(Boolean).join("・");
    text(ctx, note, cx, noteY, s.note, P.dim, { align: "center", maxW: w - s.note * 2 });
  } else {
    text(ctx, c.grade.note, cx, noteY, s.note, P.dim, { align: "center", maxW: w - s.note * 2 });
  }
}

interface Tile { label: string; value: string; unit: string; color?: string }
function tiles(c: CardData): Tile[] {
  const third: Tile = c.avg > 0
    ? { label: `平均出 ${c.topLabel}`, value: c.avg.toFixed(1), unit: "抽" }
    : { label: "目前已墊", value: fmtInt(c.pity.now), unit: c.pity.max > 0 ? `/ ${c.pity.max} 抽` : "抽" };
  return [
    { label: "總抽數", value: fmtInt(c.total), unit: "抽" },
    { label: `${c.topLabel} 數量`, value: fmtInt(c.top), unit: "個", color: "gold" },
    third,
    { label: `${c.topLabel} 出率`, value: c.rate, unit: "" },
  ];
}

function tile(ctx: Ctx, t: Tile, x: number, y: number, w: number, h: number, P: Pal, s: { label: number; value: number; unit: number; pad: number }) {
  panel(ctx, x, y, w, h, s.label * 0.85, P);
  text(ctx, t.label, x + s.pad, y + s.pad + s.label * 0.85, s.label, P.dim, { maxW: w - s.pad * 2, weight: 600 });
  const unitW = t.unit ? measurer(ctx, 600)(" " + t.unit, s.unit) : 0;
  const vs = fitSize(measurer(ctx, 700, NUM), t.value, w - s.pad * 2 - unitW, s.value, Math.round(s.value * 0.5));
  const vy = y + h - s.pad * 0.9;
  const vw = text(ctx, t.value, x + s.pad, vy, vs, t.color === "gold" ? P.gold : P.text, { weight: 700, family: NUM });
  if (t.unit) text(ctx, t.unit, x + s.pad + vw + s.unit * 0.35, vy, s.unit, P.dim, { weight: 600, maxW: w - s.pad * 2 - vw });
}

function avatar(ctx: Ctx, f: CardFace, cx: number, cy: number, d: number, P: Pal, imgs: Images) {
  const r = d / 2;
  const bg = ctx.createRadialGradient(cx, cy - r * 0.4, 0, cx, cy, r);
  bg.addColorStop(0, rgba(P.goldFill, 0.38));
  bg.addColorStop(1, P.panel2);
  ctx.beginPath();
  ctx.arc(cx, cy, r, 0, Math.PI * 2);
  ctx.fillStyle = bg;
  ctx.fill();
  const img = f.icon ? imgs.get(f.icon) : null;
  if (img && img.naturalWidth > 0) {
    ctx.save();
    ctx.beginPath();
    ctx.arc(cx, cy, r - d * 0.04, 0, Math.PI * 2);
    ctx.clip();
    const k = Math.max(d / img.naturalWidth, d / img.naturalHeight);
    const iw = img.naturalWidth * k;
    const ih = img.naturalHeight * k;
    ctx.drawImage(img, cx - iw / 2, cy - ih / 2, iw, ih);
    ctx.restore();
  } else {
    const ch = Array.from(f.name.replace(/^[『「]/, "").trim())[0] ?? "?";
    font(ctx, Math.round(d * 0.42), 700);
    ctx.fillStyle = P.gold;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(ch, cx, cy + d * 0.02);
    ctx.textBaseline = "alphabetic";
  }
  ctx.beginPath();
  ctx.arc(cx, cy, r - d * 0.015, 0, Math.PI * 2);
  ctx.lineWidth = d * 0.03;
  ctx.strokeStyle = rgba(P.goldFill, 0.9);
  ctx.stroke();
}

/** 一格角色：頭像、名字、花幾抽（免費、歪了另外標）。 */
function face(ctx: Ctx, f: CardFace, cx: number, top: number, cw: number, P: Pal, imgs: Images, s: { d: number; name: number; pity: number }) {
  avatar(ctx, f, cx, top + s.d / 2, s.d, P, imgs);
  const ny = top + s.d + s.name * 1.45;
  const nsz = fitSize(measurer(ctx, 700), f.name, cw - 16, s.name, Math.round(s.name * 0.78));
  text(ctx, f.name, cx, ny, nsz, P.text, { align: "center", weight: 700, maxW: cw - 16 });
  const py = ny + s.pity * 1.35;
  const label = f.free ? "免費" : `${f.pity} 抽`;
  font(ctx, s.pity, 600, NUM);
  const lw = ctx.measureText(label).width;
  const tagW = f.lose ? s.pity * 1.55 : 0;
  const gap = f.lose ? s.pity * 0.35 : 0;
  const x0 = cx - (lw + gap + tagW) / 2;
  text(ctx, label, x0, py, s.pity, f.free ? P.dim : P.text, { weight: 600, family: NUM });
  if (f.lose) {
    const tx = x0 + lw + gap;
    ctx.beginPath();
    ctx.roundRect(tx, py - s.pity * 0.98, tagW, s.pity * 1.3, s.pity * 0.3);
    ctx.fillStyle = rgba(P.danger.startsWith("#") ? P.danger : "#f47c7c", 0.18);
    ctx.fill();
    text(ctx, "歪", tx + tagW / 2, py - s.pity * 0.08, s.pity * 0.82, P.danger, { align: "center", weight: 700 });
  }
}

/** 角色格子：n 個、每列 cols 個，不滿一列的置中。 */
function faceGrid(ctx: Ctx, c: CardData, x: number, top: number, w: number, avail: number, cols: number, maxRows: number, rowH: number, P: Pal, imgs: Images, s: { d: number; name: number; pity: number; empty: number }) {
  const list = c.faces.slice(0, cols * maxRows);
  if (!list.length) {
    const h = Math.min(avail, rowH * 1.15);
    const y = top + (avail - h) / 2;
    panel(ctx, x, y, w, h, s.empty * 0.8, P, P.panel2);
    const has = c.pity.pool && c.pity.now > 0;
    text(ctx, `還沒抽到 ${c.topLabel}`, x + w / 2, y + h / 2 + (has ? -s.empty * 0.15 : s.empty * 0.35), s.empty, P.text, { align: "center", weight: 700, maxW: w - s.empty });
    if (has) text(ctx, `${c.pity.pool}目前已墊 ${c.pity.now} 抽`, x + w / 2, y + h / 2 + s.empty * 1.15, s.empty * 0.72, P.dim, { align: "center", maxW: w - s.empty });
    return;
  }
  const rows = Math.ceil(list.length / cols);
  const cw = w / cols;
  const y0 = top + Math.max(0, (avail - rows * rowH) / 2);
  for (let r = 0; r < rows; r++) {
    const row = list.slice(r * cols, r * cols + cols);
    const sx = x + (w - row.length * cw) / 2;
    row.forEach((f, i) => face(ctx, f, sx + cw * i + cw / 2, y0 + r * rowH, cw, P, imgs, s));
  }
}

function facesTitle(ctx: Ctx, c: CardData, x: number, y: number, w: number, size: number, sub: number, P: Pal) {
  const tw = text(ctx, `最近出的 ${c.topLabel}`, x, y, size, P.text, { weight: 700 });
  if (c.fastest !== null && c.slowest !== null && c.faces.length) {
    text(ctx, `最快 ${c.fastest} 抽・最久 ${c.slowest} 抽`, x + w, y, sub, P.dim, { align: "right", maxW: w - tw - sub });
  }
}

function footer(ctx: Ctx, x: number, y: number, w: number, big: number, small: number, P: Pal, gc: string) {
  const s = big * 1.05;
  ctx.beginPath();
  ctx.roundRect(x, y - s * 0.82, s, s, s * 0.28);
  ctx.fillStyle = rgba(gc, 0.9);
  ctx.fill();
  font(ctx, Math.round(s * 0.62), 800);
  ctx.fillStyle = P.bg;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText("歐", x + s / 2, y - s * 0.32);
  ctx.textBaseline = "alphabetic";
  const w1 = text(ctx, "歐非手帳", x + s + big * 0.4, y, big, P.text, { weight: 700 });
  text(ctx, "LuckLedger", x + s + big * 0.4 + w1 + big * 0.35, y, small, P.dim, { weight: 600, family: NUM });
  text(ctx, PROJECT_LABEL, x + w, y, small, P.faint, { align: "right" });
}

function portrait(ctx: Ctx, c: CardData, P: Pal, gc: string, theme: CardTheme, imgs: Images) {
  const { w, h } = SIZES.portrait;
  const M = 72;
  const IW = w - M * 2;
  badge(ctx, c, M, 84, 112, P, gc, theme);
  const hb = title(ctx, c, M + 112 + 32, 84, IW - 144, 72, 50, 32, P);
  const gy = Math.max(268, hb + 48);
  gradeBlock(ctx, c, M, gy, IW, 400, P, { kicker: 34, big: 168, min: 90, note: 30, bar: 16 });
  const ty = gy + 400 + 32;
  const tw = (IW - 24) / 2;
  tiles(c).forEach((t, i) => tile(ctx, t, M + (i % 2) * (tw + 24), ty + Math.floor(i / 2) * 190, tw, 170, P, { label: 30, value: 88, unit: 34, pad: 32 }));
  const fy = ty + 360 + 44;
  facesTitle(ctx, c, M, fy + 40, IW, 40, 30, P);
  const top = fy + 80;
  const bottom = h - 150;
  faceGrid(ctx, c, M, top, IW, bottom - top, 3, 2, 272, P, imgs, { d: 150, name: 34, pity: 30, empty: 44 });
  ctx.fillStyle = P.line;
  ctx.fillRect(M, h - 118, IW, 2);
  footer(ctx, M, h - 60, IW, 34, 26, P, gc);
}

function landscape(ctx: Ctx, c: CardData, P: Pal, gc: string, theme: CardTheme, imgs: Images) {
  const { w, h } = SIZES.landscape;
  const M = 44;
  const LW = 460;
  badge(ctx, c, M, 44, 84, P, gc, theme);
  const hb = title(ctx, c, M + 84 + 22, 44, LW - 106, 50, 28, 22, P);
  const gy = Math.max(176, hb + 30);
  gradeBlock(ctx, c, M, gy, LW, h - 104 - gy, P, { kicker: 24, big: 124, min: 64, note: 22, bar: 12 });
  const RX = M + LW + 28;
  const RW = w - M - RX;
  const tw = (RW - 14 * 3) / 4;
  tiles(c).forEach((t, i) => tile(ctx, t, RX + i * (tw + 14), 44, tw, 132, P, { label: 20, value: 52, unit: 20, pad: 18 }));
  facesTitle(ctx, c, RX, 226, RW, 26, 20, P);
  const top = 248;
  const bottom = h - 86;
  faceGrid(ctx, c, RX, top, RW, bottom - top, 4, 2, 172, P, imgs, { d: 102, name: 22, pity: 20, empty: 30 });
  footer(ctx, M, h - 36, w - M * 2, 26, 19, P, gc);
}

/** 把卡片畫在 ctx 上（ctx 的畫布必須是 SIZES[layout] 的大小）。 */
export function drawCard(ctx: Ctx, c: CardData, layout: Layout, theme: CardTheme, imgs: Images) {
  const P = PAL[theme];
  const gc = P.games[c.game] ?? P.accent;
  const { w, h } = SIZES[layout];
  ctx.save();
  background(ctx, w, h, P, gc, c.game, theme, layout === "portrait" ? 2 : 1.5);
  if (layout === "portrait") portrait(ctx, c, P, gc, theme, imgs);
  else landscape(ctx, c, P, gc, theme, imgs);
  ctx.restore();
}

/** 載入角色圖片（本機圖片快取，帶 CORS，畫布才不會因跨來源而無法匯出）。載不到的是 null。 */
export async function loadImages(srcs: string[], timeoutMs = 5000): Promise<Images> {
  const m: Images = new Map();
  await Promise.all(
    [...new Set(srcs.filter(Boolean))].map(
      (src) =>
        new Promise<void>((res) => {
          const img = new Image();
          img.crossOrigin = "anonymous";
          const done = (ok: boolean) => {
            clearTimeout(t);
            m.set(src, ok ? img : null);
            res();
          };
          const t = setTimeout(() => done(false), timeoutMs);
          img.onload = () => done(img.naturalWidth > 0);
          img.onerror = () => done(false);
          img.src = src;
        }),
    ),
  );
  return m;
}

export interface Rendered { blob: Blob; bytes: Uint8Array; dataUrl: string; width: number; height: number; noImages: boolean }

const toBlob = (cv: HTMLCanvasElement) => new Promise<Blob | null>((res) => cv.toBlob(res, "image/png"));
const toDataUrl = (b: Blob) =>
  new Promise<string>((res, rej) => {
    const r = new FileReader();
    r.onload = () => res(String(r.result));
    r.onerror = () => rej(r.error);
    r.readAsDataURL(b);
  });

/** 畫一張完整大小的卡片並輸出 PNG。畫布因圖片無法匯出時，改用名稱首字重畫（預覽與存檔同一張）。 */
export async function renderCard(c: CardData, layout: Layout, theme: CardTheme, imgs: Images): Promise<Rendered> {
  const { w, h } = SIZES[layout];
  // 每次都用新的畫布：畫布一旦被跨來源圖片「汙染」就永遠無法匯出，清空也沒用
  const paint = (m: Images) => {
    const cv = document.createElement("canvas");
    cv.width = w;
    cv.height = h;
    const ctx = cv.getContext("2d");
    if (!ctx) throw new Error("這台電腦無法產生圖片");
    drawCard(ctx, c, layout, theme, m);
    return { cv, ctx };
  };
  let noImages = false;
  let blob: Blob | null = null;
  try {
    const { cv, ctx } = paint(imgs);
    ctx.getImageData(0, 0, 1, 1);
    blob = await toBlob(cv);
  } catch {
    blob = null;
  }
  if (!blob) {
    noImages = imgs.size > 0;
    blob = await toBlob(paint(new Map()).cv);
  }
  if (!blob) throw new Error("圖片產生失敗");
  const bytes = new Uint8Array(await blob.arrayBuffer());
  return { blob, bytes, dataUrl: await toDataUrl(blob), width: w, height: h, noImages };
}
