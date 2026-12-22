import { describe, expect, it } from "vitest";
import { fillTrend, fmtTs, maskUid, pct, pityClass, initial } from "./format";

describe("format", () => {
  it("fmtTs 保留伺服器原文的牆上時間", () => {
    expect(fmtTs("2025-03-04 05:06:07")).toBe("2025-03-04 05:06");
    expect(fmtTs("2023-04-27T10:00:00+08:00", true)).toBe("2023-04-27 10:00:00");
    expect(fmtTs("2025/3/4 5:06")).toBe("2025-03-04 05:06");
    expect(fmtTs("")).toBe("—");
    expect(fmtTs("1741064767")).toMatch(/^2025-03-0\d /);
  });
  it("百分比與遮蔽", () => {
    expect(pct(1, 3)).toBe("33.3%");
    expect(pct(1, 0)).toBe("—");
    expect(maskUid("123456789", true)).toBe("12•••••89");
    expect(maskUid("123456789", false)).toBe("123456789");
    expect(maskUid("abc", true)).toBe("•••");
  });
  it("趨勢補齊空月份", () => {
    const t = { months: [{ key: "2024-11", total: 1, t3: 0, t2: 0, t1: 1, t0: 0 }, { key: "2025-02", total: 2, t3: 1, t2: 0, t1: 1, t0: 0 }], days: [], unknown: 0 };
    expect(fillTrend(t, "months").map((b) => b.key)).toEqual(["2024-11", "2024-12", "2025-01", "2025-02"]);
    const d = { months: [], days: [{ key: "2025-01-30", total: 1, t3: 0, t2: 0, t1: 1, t0: 0 }, { key: "2025-02-02", total: 1, t3: 0, t2: 0, t1: 1, t0: 0 }], unknown: 0 };
    expect(fillTrend(d, "days").length).toBe(4);
  });
  it("出金快慢分類", () => {
    expect(pityClass(30, 60, 90, false)).toBe("lo");
    expect(pityClass(80, 60, 90, false)).toBe("hi");
    expect(pityClass(80, 60, 90, true)).toBe("");
    expect(initial("『灰姑娘』")).toBe("灰");
  });
});
