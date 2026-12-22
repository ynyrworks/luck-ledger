import { afterEach, describe, expect, it, vi } from "vitest";
import { activeTweens, motionOK, setMotionOverride, setMotionSetting, shouldAnimate, tween } from "./motion";

afterEach(() => {
  vi.unstubAllGlobals();
  setMotionOverride(null);
  setMotionSetting(true);
});

describe("動畫開關", () => {
  it("設定關閉或系統要求減少動態，任一成立就不動", () => {
    expect(shouldAnimate(true, false)).toBe(true);
    expect(shouldAnimate(false, false)).toBe(false);
    expect(shouldAnimate(true, true)).toBe(false);
  });

  it("prefers-reduced-motion 生效時 motionOK 為 false", () => {
    vi.stubGlobal("matchMedia", (q: string) => ({ matches: q.includes("reduce") }));
    setMotionSetting(true);
    expect(motionOK()).toBe(false);
    vi.stubGlobal("matchMedia", () => ({ matches: false }));
    expect(motionOK()).toBe(true);
    setMotionSetting(false);
    expect(motionOK()).toBe(false);
  });

  it("動畫停用時數字直接到終值，不排程任何影格", () => {
    setMotionSetting(false);
    const raf = vi.fn();
    vi.stubGlobal("requestAnimationFrame", raf);
    const seen: number[] = [];
    tween(0, 80, 600, (v) => seen.push(v));
    expect(seen).toEqual([80]);
    expect(raf).not.toHaveBeenCalled();
    expect(activeTweens()).toBe(0);
  });

  it("動畫開啟時逐格前進，結束後歸零", () => {
    vi.stubGlobal("matchMedia", () => ({ matches: false }));
    let now = 0;
    const queue: ((t: number) => void)[] = [];
    vi.stubGlobal("requestAnimationFrame", (f: (t: number) => void) => queue.push(f));
    vi.stubGlobal("cancelAnimationFrame", () => {});
    vi.stubGlobal("performance", { now: () => now });
    const seen: number[] = [];
    tween(0, 100, 100, (v) => seen.push(Math.round(v)));
    expect(activeTweens()).toBe(1);
    now = 50;
    queue.shift()!(now);
    now = 100;
    queue.shift()!(now);
    expect(seen[0]).toBeGreaterThan(50);
    expect(seen.at(-1)).toBe(100);
    expect(activeTweens()).toBe(0);
  });
});
