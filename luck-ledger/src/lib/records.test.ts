import { describe, expect, it } from "vitest";
import { dayStart, filterRecords, pickName } from "./records";
import type { RecordRow } from "./types";

const row = (over: Partial<RecordRow>): RecordRow => ({
  kind: "char", poolType: "a", poolName: "限定池", name: "甲", rarity: 3, tier: 1, isFree: false, isNew: false, gift: false, gachaTs: "", timeMs: 0, seqId: "", ...over,
});
const at = (y: number, m: number, d: number, h = 12) => new Date(y, m - 1, d, h).getTime();
const rows = [
  row({ name: "希兒", tier: 3, timeMs: at(2026, 12, 20), poolType: "a" }),
  row({ name: "三月七", tier: 2, timeMs: at(2026, 12, 10), poolType: "b", poolName: "常駐池" }),
  row({ name: "低星物品", tier: 1, timeMs: at(2026, 11, 30, 23) }),
  row({ name: "沒有時間", tier: 3, timeMs: 0 }),
];
const none = { pool: "", tier: 0, q: "", from: "", to: "" };
const time = (r: RecordRow) => r.timeMs;
const names = (f: Partial<typeof none>) => filterRecords(rows, { ...none, ...f }, time).map((r) => r.name);

describe("紀錄篩選", () => {
  it("不篩選時全部列出", () => expect(names({})).toHaveLength(4));
  it("只看最高稀有度", () => expect(names({ tier: 3 })).toEqual(["希兒", "沒有時間"]));
  it("卡池", () => expect(names({ pool: "b" })).toEqual(["三月七"]));
  it("搜尋名稱或卡池，不分大小寫與前後空白", () => {
    expect(names({ q: " 希 " })).toEqual(["希兒"]);
    expect(names({ q: "常駐" })).toEqual(["三月七"]);
    expect(filterRecords([row({ name: "Seele" })], { ...none, q: "seele" }, time)).toHaveLength(1);
  });
  it("日期範圍含起訖日整天；沒有時間的不列出", () => {
    expect(names({ from: "2026-12-10", to: "2026-12-20" })).toEqual(["希兒", "三月七"]);
    expect(names({ from: "2026-12-11" })).toEqual(["希兒"]);
    expect(names({ to: "2026-11-30" })).toEqual(["低星物品"]);
    expect(names({ from: "2026-12-21" })).toEqual([]);
  });
  it("條件可以疊加", () => expect(names({ tier: 3, from: "2026-12-01", q: "希" })).toEqual(["希兒"]));
  it("用顯示名稱搜尋（圖鑑補上的名稱）", () => {
    const r = [row({ name: "ID 1102", itemId: "1102" })];
    expect(filterRecords(r, { ...none, q: "希兒" }, time, () => "希兒")).toHaveLength(1);
  });
  it("dayStart", () => {
    expect(dayStart("2026-12-22")).toBe(new Date(2026, 11, 22).getTime());
    expect(dayStart("亂寫")).toBeNaN();
  });
  it("原始英文名稱也搜得到（顯示已換成繁中）", () => {
    const en = [row({ name: "庫拉蒂", alias: "Gratia" })];
    expect(filterRecords(en, { ...none, q: "gratia" }, () => 0).length).toBe(1);
    expect(filterRecords(en, { ...none, q: "庫拉" }, () => 0).length).toBe(1);
  });
});

describe("pickName", () => {
  it("原名有漢字就保留", () => expect(pickName("希兒", "希兒（圖鑑）")).toBe("希兒"));
  it("英文或其他語系名稱換成圖鑑的繁中名", () => {
    expect(pickName("Seele", "希兒")).toBe("希兒");
    expect(pickName("ホタル", "螢")).toBe("螢");
  });
  it("圖鑑也沒有中文名（例如只有英文的邦布）時保留原名", () => {
    expect(pickName("邦布", "Bangboo")).toBe("邦布");
    expect(pickName("Sharkboo", "Sharkboo X")).toBe("Sharkboo");
  });
  it("沒有名稱或只有代號時用圖鑑名稱，再不行用編號", () => {
    expect(pickName("", "希兒", "1102")).toBe("希兒");
    expect(pickName("ID 1102", "", "1102")).toBe("ID 1102");
    expect(pickName("", "", "1102")).toBe("編號 1102");
    expect(pickName("", "")).toBe("未知物品");
  });
});
