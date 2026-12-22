import { describe, expect, it } from "vitest";
import { rarityParts } from "./rarity";

const labels: [string, string, string] = ["5★", "4★", "3★"];
const names = (p: { label: string; value: number }[]) => p.map((x) => `${x.label}:${x.value}`);

describe("稀有度圓環", () => {
  it("一般情況三級都列", () => {
    expect(names(rarityParts({ labels, top: 116, mid: 851, low: 5984, total: 6951, unknownLabel: "其他" }))).toEqual(["5★:116", "4★:851", "3★:5984"]);
  });
  it("白銀之城：3★ 是 0 而有「3★ 或 4★」時，不顯示 3★ 0", () => {
    expect(names(rarityParts({ labels, top: 9, mid: 76, low: 0, total: 670, unknownLabel: "3★ 或 4★" }))).toEqual(["5★:9", "4★:76", "3★ 或 4★:585"]);
  });
  it("有明確的 3★ 時照樣列出，未區分的另外列", () => {
    expect(names(rarityParts({ labels, top: 9, mid: 76, low: 20, total: 670, unknownLabel: "3★ 或 4★" }))).toEqual(["5★:9", "4★:76", "3★:20", "3★ 或 4★:565"]);
  });
  it("沒有未區分的抽數時，3★ 是 0 也照實列出", () => {
    expect(names(rarityParts({ labels, top: 1, mid: 2, low: 0, total: 3, unknownLabel: "3★ 或 4★" }))).toEqual(["5★:1", "4★:2", "3★:0"]);
  });
  it("各項加起來等於總抽數", () => {
    const p = rarityParts({ labels, top: 9, mid: 76, low: 0, total: 670, unknownLabel: "3★ 或 4★" });
    expect(p.reduce((a, x) => a + x.value, 0)).toBe(670);
  });
});
