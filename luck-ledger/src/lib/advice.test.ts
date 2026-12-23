import { describe, expect, it } from "vitest";
import { ago, freshness, isOffline, nextStep, tsToMs, updatePlan } from "./advice";

const DAY = 864e5;

describe("下一步提示", () => {
  it("離線", () => {
    expect(isOffline("請求 as.gryphline.com 失敗：無法連線")).toBe(true);
    expect(isOffline("連不上圖片來源（可能沒有網路）")).toBe(true);
    expect(isOffline("伺服器回應錯誤（retcode -101）")).toBe(false);
    expect(nextStep("連不上圖片來源（可能沒有網路）", { kind: "icons" })).toContain("從資料夾匯入");
    expect(nextStep("請求官方伺服器失敗：無法連線", { kind: "silver", game: "silverpalace" })).toContain("一鍵讀取");
    expect(nextStep("請求 x 失敗：無法連線", { kind: "sync", game: "hsr" })).toContain("連上網路後");
  });
  it("登入過期依遊戲給不同做法", () => {
    expect(nextStep("帳號 token 換取授權失敗（token 可能已失效，請重新登入）", { kind: "sync", game: "endfield" })).toContain("重新加入帳號");
    expect(nextStep("授權已過期（代碼 401）", { kind: "silver", game: "silverpalace" })).toContain("一鍵讀取");
    expect(nextStep("鷹角帳號 token 已失效", { kind: "sync", game: "arknights" })).toContain("重新加入帳號");
    expect(nextStep("Yostar 登入已失效，請按「登入」重新登入一次", { kind: "sync", game: "arknights_yostar" })).toContain("帳號中心視窗重新登入");
    expect(nextStep("喚取紀錄網址已過期（大約 1 小時內有效）", { kind: "sync", game: "wuwa" })).toContain("喚取紀錄");
    expect(nextStep("記錄檔裡找不到喚取紀錄網址", { kind: "sync", game: "wuwa" })).toContain("貼上紀錄網址");
  });
  it("找不到遊戲快取、限流、取消、其他", () => {
    expect(nextStep("遊戲快取裡找不到抽卡紀錄網址，請在遊戲內開啟一次", { kind: "sync", game: "zzz" })).toContain("先在遊戲裡開一次");
    expect(nextStep("HTTP 429", { kind: "silver", game: "silverpalace" })).toContain("不要連續重按");
    expect(nextStep("已取消（已下載的圖片會保留）", { kind: "icons" })).toContain("接著抓");
    expect(nextStep("已取消", { kind: "sync" })).toContain("接著更新");
    expect(nextStep("伺服器回應錯誤（HTTP 503）", { kind: "sync" })).toContain("晚一點再試");
    expect(nextStep("奇怪的錯誤", { kind: "sync" })).toContain("再試一次");
    expect(nextStep("", { kind: "sync" })).toBe("");
  });
});

describe("時間與新鮮度", () => {
  it("tsToMs", () => {
    expect(tsToMs("1741064767")).toBe(1741064767000);
    expect(tsToMs("1741064767123")).toBe(1741064767123);
    expect(tsToMs("2025-03-04 05:06:07")).toBe(new Date(2025, 2, 4, 5, 6, 7).getTime());
    expect(tsToMs("")).toBe(0);
    expect(tsToMs("亂寫")).toBe(0);
  });
  it("超過七天提醒更新；沒同步過就看最新一筆紀錄", () => {
    const now = new Date(2026, 11, 22, 12).getTime();
    expect(freshness("2026-12-22 08:00:00", 0, now)).toMatchObject({ level: "fresh", text: "今天更新" });
    expect(freshness("2026-12-19 08:00:00", 0, now)).toMatchObject({ level: "ok", days: 3 });
    expect(freshness("2026-12-10 08:00:00", 0, now)).toMatchObject({ level: "stale", text: "12 天前更新" });
    expect(freshness("", now - 9 * DAY, now)).toMatchObject({ level: "stale", text: "最新紀錄在9 天前" });
    expect(freshness("", 0, now).level).toBe("never");
    expect(ago(now - 40 * DAY, now)).toBe("1 個月前");
    expect(ago(now - 1 * DAY, now)).toBe("昨天");
  });
});

describe("能不能直接更新", () => {
  it("白銀之城永遠不自動；終末地要有保存的登入", () => {
    expect(updatePlan("silverpalace", false, { hasToken: false }).auto).toBe(false);
    expect(updatePlan("silverpalace", true, { hasToken: true }).auto).toBe(false);
    expect(updatePlan("endfield", true, { hasToken: false }).auto).toBe(false);
    expect(updatePlan("endfield", true, { hasToken: true }).auto).toBe(true);
    expect(updatePlan("hsr", true, { hasToken: false }).auto).toBe(true);
    expect(updatePlan("zzz", true, undefined).auto).toBe(false);
    expect(updatePlan("arknights", true, { hasToken: false }).auto).toBe(false);
    expect(updatePlan("wuwa", true, { hasToken: false }).auto).toBe(true);
    expect(updatePlan("nte", false, { hasToken: false }).reason).toContain("只能匯入");
    expect(updatePlan("promilia", false, { hasToken: false }).reason).toContain("只能匯入");
    expect(updatePlan("arknights_yostar", true, { hasToken: false }).auto).toBe(false);
    expect(updatePlan("arknights_yostar", true, { hasToken: true }).auto).toBe(true);
  });
});
