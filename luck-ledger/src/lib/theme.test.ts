import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { contrast, parseTokens, resolveTheme } from "./theme";

// 直接讀 app.css 的原文（vitest 預設不處理 CSS 內容）
const css = readFileSync(new URL("../app.css", import.meta.url), "utf8");

describe("佈景", () => {
  it("跟隨系統、淺色、深色", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveTheme("dark", false)).toBe("dark");
    expect(resolveTheme(undefined, false)).toBe("light");
  });

  it("對比計算", () => {
    expect(contrast("#000000", "#ffffff")).toBeCloseTo(21, 5);
    expect(contrast("#777", "#fff")).toBeCloseTo(4.48, 1);
  });

  for (const theme of ["dark", "light"] as const) {
    const t = parseTokens(css, theme);
    const surfaces = ["--bg", "--panel", "--panel2"];

    it(`${theme}：兩套佈景的變數齊全`, () => {
      for (const k of ["--bg", "--panel", "--panel2", "--panel3", "--line", "--line-strong", "--text", "--text-dim", "--text-faint", "--accent", "--accent-ink", "--focus",
        "--ok", "--warn", "--danger", "--gold", "--purple", "--blue", "--gold-fill", "--purple-fill", "--blue-fill", "--danger-fill", "--ok-fill",
        "--g-endfield", "--g-zzz", "--g-hsr", "--g-silverpalace", "--g-genshin", "--g-wuwa", "--g-arknights", "--g-nte", "--g-arknights_yostar", "--g-promilia"]) expect(t[k], `${theme} 缺少 ${k}`).toMatch(/^#/);
    });

    it(`${theme}：文字對比至少 4.5:1`, () => {
      for (const fg of ["--text", "--text-dim", "--text-faint", "--accent", "--ok", "--warn", "--danger", "--gold", "--purple", "--blue"]) {
        for (const bg of surfaces) expect(contrast(t[fg], t[bg]), `${theme} ${fg} on ${bg}`).toBeGreaterThanOrEqual(4.5);
      }
      // 主要按鈕上的字、選取中的側欄項目（panel3 底）
      expect(contrast(t["--accent-ink"], t["--accent"]), `${theme} 主要按鈕`).toBeGreaterThanOrEqual(4.5);
      expect(contrast(t["--text"], t["--panel3"]), `${theme} 選取項目`).toBeGreaterThanOrEqual(4.5);
      expect(contrast(t["--text-dim"], t["--panel3"]), `${theme} 次要文字在 panel3`).toBeGreaterThanOrEqual(4.5);
    });

    it(`${theme}：圖表填色、遊戲主色與焦點外框至少 3:1`, () => {
      for (const fg of ["--gold-fill", "--purple-fill", "--blue-fill", "--danger-fill", "--ok-fill", "--g-endfield", "--g-zzz", "--g-hsr", "--g-silverpalace", "--g-genshin", "--g-wuwa", "--g-arknights", "--g-nte", "--g-arknights_yostar", "--g-promilia", "--focus", "--line-strong"]) {
        for (const bg of fg === "--line-strong" ? ["--bg"] : surfaces) {
          // 輸入框外框（line-strong）只要求看得出邊界
          expect(contrast(t[fg], t[bg]), `${theme} ${fg} on ${bg}`).toBeGreaterThanOrEqual(fg === "--line-strong" ? 1.5 : 3);
        }
      }
      // 遊戲徽章：主色底配 panel 色的字
      for (const g of ["--g-endfield", "--g-zzz", "--g-hsr", "--g-silverpalace", "--g-genshin", "--g-wuwa", "--g-arknights", "--g-nte", "--g-arknights_yostar", "--g-promilia"]) expect(contrast(t["--panel"], t[g]), `${theme} 徽章 ${g}`).toBeGreaterThanOrEqual(3);
    });
  }
});
