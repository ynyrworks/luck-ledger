// 動畫總開關：設定裡的「動畫」與系統的「減少動態效果」任一要求停用，就不做任何動態。
// CSS 動畫由 app.css 的 data-motion 與 prefers-reduced-motion 規則處理；這裡管 JS 驅動的數字跳動與出金動畫。

let settingOn = true;
let override: boolean | null = null;

export function shouldAnimate(setting: boolean, prefersReduced: boolean): boolean {
  return setting && !prefersReduced;
}

export function prefersReduced(): boolean {
  return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

export function setMotionSetting(on: boolean) {
  settingOn = on;
}

/** 測試截圖用：暫時強制開或關（null 取消）。 */
export function setMotionOverride(v: boolean | null) {
  override = v;
}

export function motionOK(): boolean {
  if (override !== null) return override;
  return shouldAnimate(settingOn, prefersReduced());
}

let active = 0;
/** 還在跑的數字動畫數量（截圖時用來判斷畫面是否穩定）。 */
export const activeTweens = () => active;

const easeOut = (t: number) => 1 - Math.pow(1 - t, 3);

/** 數值從 from 漸變到 to；動畫停用時直接給終值。回傳取消函式。 */
export function tween(from: number, to: number, ms: number, onUpdate: (v: number) => void): () => void {
  if (!motionOK() || from === to || ms <= 0 || typeof requestAnimationFrame !== "function") {
    onUpdate(to);
    return () => {};
  }
  let raf = 0;
  let done = false;
  const t0 = performance.now();
  active++;
  const finish = () => {
    if (!done) {
      done = true;
      active--;
    }
  };
  const step = (now: number) => {
    const t = Math.min(1, (now - t0) / ms);
    onUpdate(from + (to - from) * easeOut(t));
    if (t < 1) raf = requestAnimationFrame(step);
    else finish();
  };
  raf = requestAnimationFrame(step);
  return () => {
    cancelAnimationFrame(raf);
    finish();
  };
}
