// 紀錄篩選（純函式，有單元測試）：卡池、稀有度、日期範圍（含起訖日整天）、名稱或卡池搜尋。
import type { RecordRow } from "./types";

export interface RecordFilter { pool: string; tier: number; q: string; from: string; to: string }

/** "YYYY-MM-DD" 的當天 00:00（本機時區）毫秒；格式不對回傳 NaN。 */
export function dayStart(d: string): number {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(d);
  return m ? new Date(+m[1], +m[2] - 1, +m[3]).getTime() : NaN;
}

export function filterRecords<T extends RecordRow>(rows: T[], f: RecordFilter, timeOf: (r: T) => number, nameOf: (r: T) => string = (r) => r.name): T[] {
  const q = f.q.trim().toLowerCase();
  const lo = f.from ? dayStart(f.from) : NaN;
  const hi = f.to ? dayStart(f.to) + 864e5 : NaN;
  const dated = !isNaN(lo) || !isNaN(hi);
  return rows.filter((r) => {
    if (f.pool && r.poolType !== f.pool) return false;
    if (f.tier && r.tier !== f.tier) return false;
    if (dated) {
      const t = timeOf(r);
      // 選了日期範圍時，沒有時間的紀錄無法判斷，不列出
      if (!(t > 0)) return false;
      if (!isNaN(lo) && t < lo) return false;
      if (!isNaN(hi) && t >= hi) return false;
    }
    if (q && ![nameOf(r), r.name, r.alias ?? "", r.poolName].some((s) => s.toLowerCase().includes(q))) return false;
    return true;
  });
}

/** 顯示名稱的挑選規則（見 state.displayName）：原名有漢字、或圖鑑也沒有中文名時保留原名。 */
const HAN = /\p{Script=Han}/u;

export function pickName(name: string | undefined, fromCatalog: string | undefined, itemId?: string): string {
  const n = (name ?? "").trim();
  const c = (fromCatalog ?? "").trim();
  if (n && !/^ID\s*\d+$/i.test(n) && (HAN.test(n) || !HAN.test(c))) return n;
  return c || n || (itemId ? `編號 ${itemId}` : "未知物品");
}
