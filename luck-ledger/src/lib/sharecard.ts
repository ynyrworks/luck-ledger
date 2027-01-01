// 分享卡片的內容：只從程式已經算好的統計（總覽的帳號摘要、統計頁的趨勢）挑欄位，不另外計算運氣。
// 純函式，有單元測試；畫圖在 sharedraw.ts。
// 隱私：卡片只放遊戲、成績、角色名與期間。UID、帳號 ID、本機路徑一律不放；帳號暱稱預設不放（使用者勾選才放）。
import type { AccountStats, AccountSummary, GameView } from "./types";
import { pct, tierLabel } from "./format";

export type Layout = "portrait" | "landscape";
export type CardTheme = "dark" | "light";

/** 直式 1080×1920（手機全螢幕、限時動態 9:16）；橫式 1200×675（貼文、Discord 的 16:9 預覽） */
export const SIZES: Record<Layout, { w: number; h: number }> = { portrait: { w: 1080, h: 1920 }, landscape: { w: 1200, h: 675 } };

export interface CardFace {
  name: string;
  pity: number;
  free: boolean;
  /** 限定池出了非 UP（歪了） */
  lose: boolean;
  /** 圖片網址（本機圖片快取）；空字串時畫名稱首字 */
  icon: string;
}

export interface CardGrade {
  label: string;
  /** g1～g7；沒有評價時是空字串 */
  key: string;
  /** 百分位 0～100；沒有評價時是 null */
  luck: number | null;
  /** 補充說明（依哪個池、為什麼沒有評價） */
  note: string;
}

/** 分享文字要用的數字（後端用固定範本組字，只接受這幾個欄位） */
export interface ShareFacts { game: string; total: number; top: number; avg: number; grade: string }

export interface CardData {
  game: string;
  gameName: string;
  /** 標誌上的字（遊戲簡稱的第一個字） */
  badge: string;
  /** 帳號暱稱；沒勾選「顯示帳號名稱」時一定是空字串 */
  who: string;
  /** 最高稀有度的稱呼（5★、6★、S 級） */
  topLabel: string;
  total: number;
  top: number;
  /** 最高稀有度出率（例：1.62%）；沒有抽數時是「—」 */
  rate: string;
  /** 平均幾抽出一個（不含免費）；0 表示還沒有 */
  avg: number;
  /** 主要卡池目前墊了幾抽 */
  pity: { pool: string; now: number; max: number };
  grade: CardGrade;
  /** 最近出的最高稀有度，新到舊，最多 8 個 */
  faces: CardFace[];
  /** 最快、最久（付費）出金抽數；少於 2 個時是 null */
  fastest: number | null;
  slowest: number | null;
  /** 統計期間（例：2024.05.01 – 2026.12.20）；紀錄沒有時間時是空字串 */
  period: string;
  share: ShareFacts;
}

export interface CardInput {
  game: string;
  gv: GameView | undefined;
  summary: AccountSummary;
  stats?: AccountStats | null;
  showName: boolean;
  name: (itemId: string | undefined, name: string) => string;
  icon: (itemId: string | undefined, name: string) => string;
}

/** 字母等級（絕區零的 S）後面加「級」，和分享文字一致。 */
export function topName(label: string): string {
  return /^[A-Za-z]+$/.test(label) ? `${label} 級` : label;
}

const dot = (d: string) => d.replace(/-/g, ".");

/** 統計期間：趨勢的每日資料本來就是所有有時間的紀錄（舊到新）。 */
export function periodOf(stats: AccountStats | null | undefined): string {
  const days = stats?.trend?.days ?? [];
  if (!days.length) return "";
  const a = days[0].key;
  const b = days[days.length - 1].key;
  return a === b ? dot(a) : `${dot(a)} – ${dot(b)}`;
}

/** 沒有紀錄時回傳 null（分享視窗顯示「還沒有紀錄」）。 */
export function buildCard(i: CardInput): CardData | null {
  const s = i.summary;
  if (!s || !(s.total > 0)) return null;
  const topLabel = topName(tierLabel(i.gv, 3));
  const gameName = i.gv?.name || i.game;
  const short = i.gv?.short || gameName;

  let grade: CardGrade;
  if (s.grade && typeof s.luck === "number") {
    grade = { label: s.grade.label, key: s.grade.key, luck: Math.max(0, Math.min(100, s.luck)), note: s.gradePool ? `依${s.gradePool}` : "" };
  } else if (i.gv?.rated === false) {
    grade = { label: "不評價", key: "", luck: null, note: "官方沒有公開機率" };
  } else {
    grade = { label: "樣本不足", key: "", luck: null, note: "紀錄還太少，再抽一陣子就能評價" };
  }

  const faces: CardFace[] = (s.recent ?? []).slice(0, 8).map((r) => {
    const nm = i.name(r.itemId, r.name) || r.name || "？";
    return { name: nm, pity: r.pity, free: r.isFree, lose: r.hasUp && r.up === false, icon: i.icon(r.itemId, nm) || i.icon(r.itemId, r.name) };
  });
  const paid = (i.stats?.pools ?? []).flatMap((p) => p.sixList.filter((x) => !x.isFree && x.pity > 0).map((x) => x.pity));
  const main = s.pools?.[0];
  const pityMax = main ? (main.pityMax > 0 ? main.pityMax : main.featuredLimit ?? 0) : 0;
  const pityNow = main ? (main.pityMax > 0 ? main.pity : main.sinceFeatured ?? main.pity) : 0;
  const who = i.showName ? (s.account.nickname ?? "").trim() : "";

  return {
    game: i.game,
    gameName,
    badge: Array.from(short)[0] ?? "?",
    who,
    topLabel,
    total: s.total,
    top: s.golds,
    rate: pct(s.golds, s.total, 2),
    avg: s.avgGold > 0 ? s.avgGold : 0,
    pity: { pool: main?.name ?? s.mainPool ?? "", now: pityNow, max: pityMax },
    grade,
    faces,
    fastest: paid.length >= 2 ? Math.min(...paid) : null,
    slowest: paid.length >= 2 ? Math.max(...paid) : null,
    period: periodOf(i.stats),
    share: { game: i.game, total: s.total, top: s.golds, avg: s.avgGold > 0 ? s.avgGold : 0, grade: s.grade?.label ?? "" },
  };
}

/** 分享視窗的社群按鈕。Discord 沒有分享網址：只複製圖片。 */
export type ShareTarget = "line" | "facebook" | "x" | "threads" | "discord";
export interface TargetInfo { id: ShareTarget; label: string; opens: boolean; done: string }
export const TARGETS: TargetInfo[] = [
  { id: "line", label: "LINE", opens: true, done: "已在瀏覽器打開 LINE 的分享頁（會帶分享文字）。圖片請到 LINE 的聊天室或記事本按 Ctrl+V 貼上。" },
  { id: "facebook", label: "Facebook", opens: true, done: "已在瀏覽器打開 Facebook。按「在想些什麼？」，再按 Ctrl+V 貼上圖片。" },
  { id: "x", label: "X", opens: true, done: "已在瀏覽器打開 X 的發文頁（已帶分享文字）。到發文框按 Ctrl+V 貼上圖片。" },
  { id: "threads", label: "Threads", opens: true, done: "已在瀏覽器打開 Threads 的發文頁（已帶分享文字）。到發文框按 Ctrl+V 貼上圖片。" },
  { id: "discord", label: "Discord", opens: false, done: "Discord 沒有分享網址，所以沒有打開網站。到 Discord 的對話框按 Ctrl+V 貼上圖片。" },
];

// ───────── 按鈕的結果訊息（純函式，方便測試「失敗時一定不顯示成功」） ─────────

export interface ShareMsg { kind: "ok" | "err" | "info"; text: string }
const errText = (e: unknown) => (e instanceof Error ? e.message : String(e)) || "原因不明";

/** 下載圖片：save 回傳存好的路徑，按取消回傳 null。只顯示檔名，不顯示整個路徑。 */
export async function runSave(save: () => Promise<string | null>): Promise<ShareMsg> {
  try {
    const p = await save();
    return p ? { kind: "ok", text: `已存好：${p.split(/[\\/]/).pop()}` } : { kind: "info", text: "已取消，沒有存檔。" };
  } catch (e) {
    return { kind: "err", text: `沒有存成功：${errText(e)}` };
  }
}

export async function runCopy(copy: () => Promise<void>): Promise<ShareMsg> {
  try {
    await copy();
    return { kind: "ok", text: "圖片已複製。到要貼上的地方按 Ctrl+V。" };
  } catch (e) {
    return { kind: "err", text: `圖片沒有複製成功：${errText(e)}` };
  }
}

/** 社群按鈕：先複製圖片；複製失敗就不打開網站。 */
export async function runShare(t: TargetInfo, copy: () => Promise<void>, open: () => Promise<void>): Promise<ShareMsg> {
  try {
    await copy();
  } catch (e) {
    return { kind: "err", text: `圖片沒有複製成功（${errText(e)}），所以沒有打開 ${t.label}。再按一次，或改用「下載圖片」。` };
  }
  if (t.opens) {
    try {
      await open();
    } catch (e) {
      return { kind: "err", text: `圖片已複製，但打不開瀏覽器（${errText(e)}）。可以自己打開 ${t.label}，再按 Ctrl+V 貼上。` };
    }
  }
  return { kind: "ok", text: `圖片已複製。${t.done}` };
}
