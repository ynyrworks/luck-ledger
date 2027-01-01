// 測試截圖腳本（--shots）：依序切到各頁、可先做幾個動作（點擊、輸入、鍵盤、等待），再截圖；
// 也能連拍數張影格來確認動畫。只在測試模式執行。
import { api, pendingCount } from "./api";
import { activeTweens, setMotionOverride } from "./motion";
import { app, bumpData, pushReveal, saveSettings } from "./state.svelte";
import { forceTheme } from "./theme";
import type { Shot, ShotAction } from "./types";

const frame = () => new Promise((r) => requestAnimationFrame(() => r(null)));
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** 還有沒跑完的（有限長度）動畫或轉場。無限循環的（骨架、進度條）不算。 */
function animating(): boolean {
  return document.getAnimations().some((a) => a.playState === "running" && Number.isFinite(Number(a.effect?.getComputedTiming().endTime)));
}

/** 等所有後端呼叫結束、數字與圖表進場完成、畫面穩定。 */
async function settle(max = 9000) {
  const t0 = performance.now();
  for (let quiet = 0; quiet < 4 && performance.now() - t0 < max; ) {
    await sleep(110);
    quiet = pendingCount() === 0 && activeTweens() === 0 && !animating() ? quiet + 1 : 0;
  }
  await frame();
  await frame();
  await sleep(180);
}

function find(sel: string): HTMLElement | null {
  if (sel.startsWith("text=")) {
    const want = sel.slice(5);
    const els = [...document.querySelectorAll<HTMLElement>("button, a, summary, label, [role=tab]")];
    return els.find((e) => e.offsetParent !== null && (e.textContent ?? "").replace(/\s+/g, "").includes(want.replace(/\s+/g, ""))) ?? null;
  }
  return document.querySelector<HTMLElement>(sel);
}

function tabbables(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>('a[href], button, input, select, textarea, summary, [tabindex]:not([tabindex="-1"])')].filter(
    (e) => !e.hasAttribute("disabled") && e.tabIndex >= 0 && e.offsetParent !== null,
  );
}

async function act(a: ShotAction) {
  if ("click" in a) {
    const el = find(a.click);
    if (!el) throw new Error(`找不到要點的元件：${a.click}`);
    el.click();
  } else if ("fill" in a) {
    const el = find(a.fill) as HTMLInputElement | null;
    if (!el) throw new Error(`找不到要輸入的欄位：${a.fill}`);
    el.value = a.value;
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  } else if ("wait" in a) {
    await sleep(a.wait);
  } else if ("key" in a) {
    (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", { key: a.key, ctrlKey: !!a.ctrl, altKey: !!a.alt, bubbles: true, cancelable: true }));
  } else if ("focus" in a) {
    (find(a.focus) as (HTMLElement & { focus(o?: { focusVisible?: boolean }): void }) | null)?.focus({ focusVisible: true });
  } else if ("tab" in a) {
    // 模擬按 n 次 Tab：照文件順序移到下一個可聚焦的元件
    const list = tabbables();
    const i = list.indexOf(document.activeElement as HTMLElement);
    (list[Math.min(list.length - 1, Math.max(0, i + a.tab))] as HTMLElement & { focus(o?: { focusVisible?: boolean }): void })?.focus({ focusVisible: true });
  } else if ("press" in a) {
    const VK: Record<string, number> = { Tab: 9, Enter: 13, Escape: 27, " ": 32, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, Home: 36, End: 35, F5: 116 };
    const base = { key: a.press, code: a.press === " " ? "Space" : a.press, windowsVirtualKeyCode: VK[a.press] ?? 0, modifiers: a.shift ? 8 : 0 };
    for (let i = 0; i < (a.times ?? 1); i++) {
      await api.testCdp("Input.dispatchKeyEvent", { type: "rawKeyDown", ...base });
      await api.testCdp("Input.dispatchKeyEvent", { type: "keyUp", ...base });
      await sleep(40);
    }
  } else if ("waitJobs" in a) {
    const t0 = performance.now();
    await sleep(300);
    while (app.jobs.some((j) => j.running) && performance.now() - t0 < a.waitJobs) await sleep(250);
    await sleep(400);
  } else if ("waitUpdate" in a) {
    const t0 = performance.now();
    await sleep(500);
    while (app.update.running && performance.now() - t0 < a.waitUpdate) await sleep(200);
    await sleep(600);
  } else if ("reducedMotion" in a) {
    await api.testCdp("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: a.reducedMotion ? "reduce" : "" }] });
  } else if ("reveal" in a) {
    const golds = (app.overview ?? []).flatMap((g) => g.accounts.flatMap((s) => s.recent.slice(0, 1).map((r) => ({ game: g.game, r }))));
    for (const g of golds.slice(0, a.reveal)) pushReveal(g.game, g.r);
  } else if ("settings" in a) {
    await saveSettings(a.settings);
  } else if ("waitFor" in a) {
    const t0 = performance.now();
    while (!document.querySelector(a.waitFor)) {
      if (performance.now() - t0 > (a.ms ?? 8000)) throw new Error(`等不到元件：${a.waitFor}`);
      await sleep(100);
    }
  } else if ("scrollTo" in a) {
    find(a.scrollTo)?.scrollIntoView({ block: "start", behavior: "instant" as ScrollBehavior });
  }
  await frame();
}

export async function runShots() {
  const shots = await api.testShots();
  // 讓頁面當作有焦點（視窗其實在螢幕外、沒有焦點），鍵盤事件與 :focus-visible 才會照常運作
  await api.testCdp("Emulation.setFocusEmulationEnabled", { enabled: true }).catch(() => {});
  for (const s of shots as (Shot & { from?: string })[]) {
    app.reveals = [];
    if (!s.keepToasts) app.toasts = [];
    await api.testSetSize(s.width, s.height);
    forceTheme(s.theme ?? null);
    setMotionOverride(s.motion === undefined ? null : s.motion);
    if (s.motion !== undefined) document.documentElement.dataset.motion = s.motion ? "on" : "off";
    await sleep(150);
    const burst = s.burst ?? 0;
    if (s.from) {
      location.hash = s.from;
      await settle();
    }
    if (location.hash === s.route) await bumpData();
    else location.hash = s.route;
    const shoot = async () => {
      for (let i = 1; i <= burst; i++) {
        await api.testCapture(s.file.replace(/\.png$/, `-${String(i).padStart(2, "0")}.png`));
        await sleep(s.burstMs ?? 60);
      }
    };
    if (burst && !s.actions?.length) {
      await frame();
      await shoot();
      continue;
    }
    await settle();
    for (const a of s.actions ?? []) await act(a);
    if (burst) {
      await shoot();
      continue;
    }
    await settle();
    const main = document.getElementById("main");
    if (main && s.scroll) {
      main.style.scrollBehavior = "auto";
      main.scrollTop = s.scroll < 0 ? main.scrollHeight : s.scroll;
      main.style.scrollBehavior = "";
      await settle();
    }
    await api.testCapture(s.file);
  }
  await api.testExit();
}
