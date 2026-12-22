// 稀有度比例（統計頁上方的圓環）要列哪幾項（純函式，有單元測試）。
export interface RarityPart { label: string; value: number; color: string }

export interface RarityInput {
  /** 最高、次高、第三級的名稱（例如 5★、4★、3★） */
  labels: [string, string, string];
  top: number; mid: number; low: number; total: number;
  /** 沒有區分稀有度的那一類要叫什麼（白銀之城的備份不分 3★ 與 4★） */
  unknownLabel: string;
}

/** 有「未區分」的抽數、而最低那一級是 0 時，不列出最低那一級：
 *  例如白銀之城同時顯示「3★ 0」和「3★ 或 4★ 585」會讓人以為真的沒有 3★。 */
export function rarityParts(i: RarityInput): RarityPart[] {
  const unknown = Math.max(0, i.total - i.top - i.mid - i.low);
  const out: RarityPart[] = [
    { label: i.labels[0], value: i.top, color: "var(--gold-fill)" },
    { label: i.labels[1], value: i.mid, color: "var(--purple-fill)" },
  ];
  if (!(i.low === 0 && unknown > 0)) out.push({ label: i.labels[2], value: i.low, color: "var(--blue-fill)" });
  if (unknown > 0) out.push({ label: i.unknownLabel, value: unknown, color: "var(--text-faint)" });
  return out;
}
