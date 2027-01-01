import { describe, expect, it } from "vitest";
import { buildCard, periodOf, runCopy, runSave, runShare, TARGETS, topName, type CardInput } from "./sharecard";
import { ellipsize, fitSize, wrapLines } from "./sharedraw";
import type { AccountStats, AccountSummary, GameView, RecentGold } from "./types";

const gv = (o: Partial<GameView> = {}): GameView => ({
  id: "hsr", name: "崩壞：星穹鐵道", short: "星穹鐵道", canSync: true, categories: [], sync: "hoyoCache", auto: "default", imports: [], retention: "", hasUp: true,
  iconGame: "hsr", preferCatalogName: false, rated: true,
  tiers: [{ tier: 3, rank: 5, label: "5★" }, { tier: 2, rank: 4, label: "4★" }, { tier: 1, rank: 3, label: "3★" }],
  ...o,
});

const gold = (name: string, pity: number, o: Partial<RecentGold> = {}): RecentGold => ({
  name, itemId: `id-${name}`, pity, isFree: false, isNew: false, poolName: "角色活動躍遷", gachaTs: "2026-12-01 10:00:00", pool: "角色活動躍遷", kind: "special", hasUp: true, up: true, ...o,
});

const summary = (o: Partial<AccountSummary> = {}): AccountSummary => ({
  account: { id: 7, game: "hsr", provider: "hoyo", uid: "800123456", roleId: "R-55667788", nickname: "小明的主帳", serverId: "prod_gf_jp", serverName: "亞服", hasToken: true, lastSync: "2026-12-20", pullCount: 1234 },
  total: 1234, golds: 18, mainPool: "角色活動躍遷", mainPity: 33, mainPityMax: 90, avgGold: 68.56,
  grade: { key: "g5", label: "小歐" }, luck: 71.6, gradePool: "角色活動躍遷", gradePrimary: true,
  pools: [{ poolType: "11", name: "角色活動躍遷", kind: "special", total: 900, six: 14, pity: 33, pityMax: 90, softStart: 74 }],
  recent: [gold("黃泉", 78), gold("姬子", 12, { up: false }), gold("希兒", 0, { isFree: true })],
  latestMs: 0, ...o,
});

const stats = (days: string[]): AccountStats => ({
  account: summary().account,
  pools: [{ kind: "special", poolType: "11", name: "角色活動躍遷", total: 900, paid: 900, free: 0, six: 3, five: 0, four: 0, pity: 33, pityMax: 90, avgSix: 45, banners: [],
    sixList: [gold("黃泉", 78), gold("姬子", 12), gold("希兒", 50, { isFree: true })] }],
  trend: { months: [], days: days.map((key) => ({ key, total: 1, t3: 0, t2: 0, t1: 1, t0: 0 })), unknown: 0 },
});

const input = (o: Partial<CardInput> = {}): CardInput => ({
  game: "hsr", gv: gv(), summary: summary(), stats: stats(["2024-05-01", "2025-01-02", "2026-12-20"]), showName: false,
  name: (_id, n) => n, icon: (id) => (id ? `http://llicon.localhost/hsr/${id}.png` : ""), ...o,
});

describe("分享卡片內容", () => {
  it("沿用帳號摘要的數字", () => {
    const c = buildCard(input())!;
    expect(c.gameName).toBe("崩壞：星穹鐵道");
    expect(c.badge).toBe("星");
    expect(c.total).toBe(1234);
    expect(c.top).toBe(18);
    expect(c.avg).toBe(68.56);
    expect(c.rate).toBe("1.46%");
    expect(c.grade).toEqual({ label: "小歐", key: "g5", luck: 71.6, note: "依角色活動躍遷" });
    expect(c.period).toBe("2024.05.01 – 2026.12.20");
    expect(c.faces.map((f) => [f.name, f.pity, f.free, f.lose])).toEqual([["黃泉", 78, false, false], ["姬子", 12, false, true], ["希兒", 0, true, false]]);
    expect(c.fastest).toBe(12);
    expect(c.slowest).toBe(78);
    expect(c.share).toEqual({ game: "hsr", total: 1234, top: 18, avg: 68.56, grade: "小歐" });
  });

  it("不放 UID、帳號 ID、伺服器代號；暱稱預設不放", () => {
    const s = JSON.stringify(buildCard(input()));
    for (const secret of ["800123456", "R-55667788", "prod_gf_jp", "小明的主帳", "hasToken", "lastSync"]) expect(s).not.toContain(secret);
    const named = buildCard(input({ showName: true }))!;
    expect(named.who).toBe("小明的主帳");
    expect(JSON.stringify(named)).not.toContain("800123456");
    // 勾了但沒有暱稱：也不會拿 UID 頂替
    const noNick = buildCard(input({ showName: true, summary: summary({ account: { ...summary().account, nickname: "" } }) }))!;
    expect(noNick.who).toBe("");
    expect(JSON.stringify(noNick)).not.toContain("800123456");
  });

  it("沒有紀錄時不做卡片", () => {
    expect(buildCard(input({ summary: summary({ total: 0, golds: 0, recent: [] }) }))).toBeNull();
  });

  it("沒有評價：官方沒公開機率與樣本不足分開說明", () => {
    const unrated = buildCard(input({ gv: gv({ rated: false }), summary: summary({ grade: undefined, luck: undefined }) }))!;
    expect(unrated.grade).toEqual({ label: "不評價", key: "", luck: null, note: "官方沒有公開機率" });
    expect(unrated.share.grade).toBe("");
    const few = buildCard(input({ summary: summary({ grade: undefined, luck: undefined }) }))!;
    expect(few.grade.label).toBe("樣本不足");
    expect(few.grade.note).toBe("紀錄還太少，再抽一陣子就能評價");
  });

  it("資料很少：沒有出金、沒有時間、沒有圖片", () => {
    const c = buildCard(input({ summary: summary({ total: 12, golds: 0, avgGold: 0, recent: [], grade: undefined, luck: undefined }), stats: null, icon: () => "" }))!;
    expect(c.faces).toEqual([]);
    expect(c.avg).toBe(0);
    expect(c.period).toBe("");
    expect(c.fastest).toBeNull();
    expect(c.pity).toEqual({ pool: "角色活動躍遷", now: 33, max: 90 });
    const noIcon = buildCard(input({ icon: () => "" }))!;
    expect(noIcon.faces.every((f) => f.icon === "")).toBe(true);
  });

  it("最多 8 個角色、同一天只寫一次日期、字母等級加「級」", () => {
    const many = Array.from({ length: 12 }, (_, i) => gold(`角色${i}`, 10 + i));
    expect(buildCard(input({ summary: summary({ recent: many }) }))!.faces).toHaveLength(8);
    expect(periodOf(stats(["2026-12-20"]))).toBe("2026.12.20");
    expect(topName("S")).toBe("S 級");
    expect(topName("5★")).toBe("5★");
    const zzz = buildCard(input({ game: "zzz", gv: gv({ id: "zzz", name: "絕區零", short: "絕區零", tiers: [{ tier: 3, rank: 4, label: "S" }] }) }))!;
    expect(zzz.topLabel).toBe("S 級");
  });

  it("白銀之城的限定保底用「距離限定」的數字", () => {
    const c = buildCard(input({ summary: summary({ pools: [{ poolType: "limited", name: "限時劇目", kind: "special", total: 50, six: 1, pity: 4, pityMax: 0, softStart: 0, featuredLimit: 120, sinceFeatured: 40 }] }) }))!;
    expect(c.pity).toEqual({ pool: "限時劇目", now: 40, max: 120 });
  });
});

describe("按鈕結果", () => {
  const boom = (m: string) => () => Promise.reject(new Error(m));
  it("存檔：成功只顯示檔名、取消、失敗", async () => {
    expect(await runSave(async () => "C:\\Users\\someone\\Pictures\\歐非手帳_hsr_20270101_直式.png")).toEqual({ kind: "ok", text: "已存好：歐非手帳_hsr_20270101_直式.png" });
    expect((await runSave(async () => null)).kind).toBe("info");
    const f = await runSave(boom("存檔沒有完成：存取被拒"));
    expect(f.kind).toBe("err");
    expect(f.text).toContain("存取被拒");
  });

  it("複製失敗不顯示成功", async () => {
    expect((await runCopy(async () => {})).kind).toBe("ok");
    const f = await runCopy(boom("剪貼簿正被其他程式使用"));
    expect(f.kind).toBe("err");
    expect(f.text).not.toContain("已複製");
  });

  it("社群：複製失敗就不打開網站", async () => {
    const x = TARGETS.find((t) => t.id === "x")!;
    let opened = 0;
    const open = async () => { opened++; };
    const f = await runShare(x, boom("剪貼簿正被其他程式使用"), open);
    expect(f.kind).toBe("err");
    expect(opened).toBe(0);
    expect(f.text).not.toMatch(/^圖片已複製/);
    const ok = await runShare(x, async () => {}, open);
    expect(ok.kind).toBe("ok");
    expect(opened).toBe(1);
    expect(ok.text).toContain("Ctrl+V");
    const browserFail = await runShare(x, async () => {}, boom("無法開啟瀏覽器"));
    expect(browserFail.kind).toBe("err");
  });

  it("Discord 只複製、不打開網站", async () => {
    const d = TARGETS.find((t) => t.id === "discord")!;
    expect(d.opens).toBe(false);
    let opened = 0;
    const r = await runShare(d, async () => {}, async () => { opened++; });
    expect(opened).toBe(0);
    expect(r.text).toContain("沒有打開網站");
  });
});

describe("排字", () => {
  // 假的量字：每個字寬度 = 字級（全形）或一半（半形）
  const at = (t: string, s: number) => Array.from(t).reduce((a, c) => a + (c.charCodeAt(0) < 256 ? s / 2 : s), 0);
  const m = (s: number) => (t: string) => at(t, s);

  it("縮小到放得下，不小於下限", () => {
    expect(fitSize(at, "原神", 200, 72, 40)).toBe(72);
    expect(fitSize(at, "明日方舟（日・英・韓服）", 600, 72, 40)).toBeLessThanOrEqual(50);
    expect(fitSize(at, "非常非常非常非常非常長的名字", 100, 72, 40)).toBe(40);
  });

  it("放不下加「…」，不切壞字", () => {
    expect(ellipsize(m(10), "短名", 100)).toBe("短名");
    const s = ellipsize(m(10), "😀😀😀😀😀😀😀😀", 40);
    expect(s.endsWith("…")).toBe(true);
    expect(s).not.toContain("\uFFFD");
    expect(at(s, 10)).toBeLessThanOrEqual(40);
  });

  it("長遊戲名斷成兩行，優先在冒號後斷", () => {
    expect(wrapLines(m(50), "崩壞：星穹鐵道", 250, 2)).toEqual(["崩壞：", "星穹鐵道"]);
    const lines = wrapLines(m(50), "非常非常非常非常非常非常長的遊戲名稱", 300, 2);
    expect(lines).toHaveLength(2);
    expect(lines[1].endsWith("…")).toBe(true);
    expect(wrapLines(m(50), "原神", 300, 2)).toEqual(["原神"]);
    expect(wrapLines(m(30), "明日方舟（日・英・韓服）", 300, 2)).toEqual(["明日方舟", "（日・英・韓服）"]);
  });
});
