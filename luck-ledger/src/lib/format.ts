// 顯示用的格式化工具（純函式，有單元測試）。
import type { GameView, TrendBucket, Trend } from "./types";

const p2 = (x: number) => String(x).padStart(2, "0");

/** 紀錄時間：純數字視為時間戳（秒或毫秒，以本機時區顯示）；文字則保留伺服器原文（RFC3339 取牆上時間）。 */
export function fmtTs(ts: string | number | undefined | null, withSeconds = false): string {
  if (ts === undefined || ts === null || ts === "") return "—";
  const s = String(ts).trim();
  if (/^\d{9,}$/.test(s)) {
    let n = Number(s);
    if (n < 1e12) n *= 1000;
    const d = new Date(n);
    return `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())} ${p2(d.getHours())}:${p2(d.getMinutes())}${withSeconds ? ":" + p2(d.getSeconds()) : ""}`;
  }
  const m = s.match(/^(\d{4})[-/](\d{1,2})[-/](\d{1,2})[T ](\d{1,2}):(\d{2})(?::(\d{2}))?/);
  if (m) return `${m[1]}-${p2(+m[2])}-${p2(+m[3])} ${p2(+m[4])}:${m[5]}${withSeconds ? ":" + (m[6] ?? "00") : ""}`;
  return s;
}

export const pct = (n: number, total: number, digits = 1) => (total > 0 ? ((n / total) * 100).toFixed(digits) + "%" : "—");
export const num = (v: unknown) => (typeof v === "number" && isFinite(v) ? v : Number(v) || 0);
export const dash = (v: number | undefined, digits = 1) => (v && v > 0 ? v.toFixed(digits) : "—");
export const fmtInt = (n: number) => n.toLocaleString("zh-TW");

/** UID 遮蔽：保留前 2 與後 2 碼。 */
export function maskUid(uid: string, on: boolean): string {
  if (!on || !uid) return uid;
  if (uid.length <= 4) return "•".repeat(uid.length);
  return uid.slice(0, 2) + "•".repeat(Math.min(uid.length - 4, 6)) + uid.slice(-2);
}

export function tierLabel(g: GameView | undefined, tier: number): string {
  const t = g?.tiers.find((x) => x.tier === tier);
  return t ? t.label : ({ 3: "金", 2: "紫", 1: "藍" } as Record<number, string>)[tier] ?? "";
}

export function initial(name: string): string {
  const s = (name || "?").replace(/^[『「]/, "").trim();
  return Array.from(s)[0] ?? "?";
}

/** 補齊沒有抽卡的月份／日期，讓時間軸連續（每日只取近 90 天）。 */
export function fillTrend(trend: Trend | undefined, mode: "months" | "days"): TrendBucket[] {
  const src = trend ? (mode === "days" ? trend.days : trend.months) : [];
  if (!src || !src.length) return [];
  const map = new Map(src.map((b) => [b.key, b]));
  const empty = (key: string): TrendBucket => ({ key, total: 0, t3: 0, t2: 0, t1: 0, t0: 0 });
  const out: TrendBucket[] = [];
  if (mode === "days") {
    const last = new Date(src[src.length - 1].key + "T00:00:00");
    const first = new Date(Math.max(+new Date(src[0].key + "T00:00:00"), +last - 89 * 864e5));
    for (let d = first; d <= last; d = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1)) {
      const k = `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())}`;
      out.push(map.get(k) ?? empty(k));
    }
  } else {
    let [y, m] = src[0].key.split("-").map(Number);
    const [ly, lm] = src[src.length - 1].key.split("-").map(Number);
    while (y < ly || (y === ly && m <= lm)) {
      const k = `${y}-${p2(m)}`;
      out.push(map.get(k) ?? empty(k));
      if (++m > 12) { m = 1; y++; }
    }
  }
  return out;
}

export function serverLabel(a: { game: string; provider: string; serverName: string; serverId: string }): string {
  if (a.game === "silverpalace") {
    const m = /^SP-(\d+)-/.exec((a as unknown as { uid: string }).uid ?? "");
    const r = m ? ({ "976": "亞服", "977": "港澳台服", "978": "歐服", "979": "美服" } as Record<string, string>)[m[1]] : "";
    return r || "本機匯入";
  }
  if (a.game === "hsr" || a.game === "zzz" || a.game === "genshin") return "米哈遊";
  if (a.game === "wuwa") return "庫洛";
  if (a.game === "arknights") return "國服";
  if (a.game === "nte" || a.game === "promilia") return "匯入檔";
  if (a.game === "arknights_yostar") return ({ jp: "日服", en: "國際服（英文）", kr: "韓服" } as Record<string, string>)[a.provider] ?? "Yostar";
  if (a.provider === "hypergryph") return "國服";
  return a.serverName || ({ "2": "亞服", "3": "歐美服" } as Record<string, string>)[a.serverId] || "國際服";
}

/** 依期望值把單次出金抽數分成 低（歐）／高（非）。 */
export function pityClass(pity: number, expected: number, hard: number, free: boolean): "" | "lo" | "hi" {
  if (!expected || free) return "";
  if (pity <= expected * 0.7) return "lo";
  if (pity >= Math.max(expected * 1.2, hard * 0.85)) return "hi";
  return "";
}

/** 樣本不足時的一句說明。白銀之城（0.5.1 起）改看「從可確定的起點抽了幾抽」，其他遊戲仍看完整間隔次數。 */
export function insufficientHint(game: string, short = false): string {
  if (game === "silverpalace") return short ? "起點明確後抽滿一輪保底才評價" : "從可確定的起點抽滿一輪保底（限時劇目 100 抽）才評價";
  return short ? "出金三次以上才評價" : "至少 3 次完整間隔才評價";
}
