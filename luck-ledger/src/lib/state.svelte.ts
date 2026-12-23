// 全域狀態（Svelte 5 runes）：應用資訊、設定、帳號、總覽、背景工作、圖片對照、提示訊息、更新佇列與路由。
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { nextStep, updatePlan } from "./advice";
import { setMotionSetting } from "./motion";
import { applyTheme } from "./theme";
import type { Account, AppInfo, AutoItem, GameOverview, GamePrefs, GamesState, GameView, IconInfo, IconSource, IconStatus, JobState, RecentGold, Settings, UpdateAvailable, UpdateProgress, UpdateStatus } from "./types";
import { pickName } from "./records";

export type Tab = "stats" | "records" | "data";
export interface Route { page: "overview" | "game" | "settings" | "games"; game: string; tab: Tab }

/** 全部支援的遊戲（預設順序，與後端 games::GAME_ORDER 相同） */
export const GAME_IDS = ["endfield", "zzz", "hsr", "silverpalace", "genshin", "wuwa", "arknights", "arknights_yostar", "nte", "promilia"] as const;
/** 0.2.2 以前就有的四款：遊戲清單還沒載入時先顯示這些，升級的使用者畫面不會跳動 */
const LEGACY = ["endfield", "zzz", "hsr", "silverpalace"];

interface Toast { id: number; text: string; hint: string; kind: "ok" | "err" | "info" }
export interface Reveal { id: number; game: string; gold: RecentGold }
export interface UpdateItem {
  game: string; accountId: number; status: "wait" | "run" | "ok" | "fail" | "cancel" | "skip"; msg: string; added: number; jobId: number;
}
/** 某款遊戲最近一次更新（或讀取）的結果，顯示在總覽卡片與該遊戲的標頭下方 */
export interface LastResult { status: "ok" | "fail" | "cancel"; msg: string; hint: string }

export const app = $state({
  info: null as AppInfo | null,
  settings: { animations: true, maskUid: true, onboarded: false, lastAccount: {}, theme: "system", autoIcons: true, autoSync: true, autoSyncOff: [], autoUpdate: true } as Settings,
  accounts: [] as Account[],
  /** 遊戲清單：顯示哪些、順序、這台電腦偵測到哪些 */
  games: null as GamesState | null,
  overview: null as GameOverview[] | null,
  overviewError: "",
  jobs: [] as JobState[],
  icons: {} as Record<string, IconStatus>,
  iconSources: [] as IconSource[],
  iconInfo: null as IconInfo | null,
  toasts: [] as Toast[],
  reveals: [] as Reveal[],
  /** 「全部更新」的進度（一款接一款）；auto 是開啟時的自動更新（安靜進行） */
  update: { running: false, cancelling: false, auto: false, items: [] as UpdateItem[] },
  /** 程式更新 */
  upd: {
    status: null as UpdateStatus | null,
    available: null as UpdateAvailable | null,
    /** 這次開啟先不提示（「稍後」） */
    later: false,
    checking: false,
    checkMsg: "",
    installing: false,
    progress: null as UpdateProgress | null,
    error: "",
  },
  lastResult: {} as Record<string, LastResult>,
  /** 資料有變動（更新、匯入完成）時遞增，頁面據此重新載入 */
  dataVersion: 0,
  /** 目前時間，每分鐘更新，用來顯示「幾天前更新」 */
  now: Date.now(),
  fatal: "",
  route: parseHash(typeof location === "undefined" ? "" : location.hash) as Route,
});

export function parseHash(h: string): Route {
  const parts = h.replace(/^#\/?/, "").split("/").filter(Boolean);
  if (parts[0] === "games") return { page: "games", game: "", tab: "stats" };
  if (parts[0] === "g" && GAME_IDS.includes(parts[1] as (typeof GAME_IDS)[number])) {
    const tab = (["stats", "records", "data"].includes(parts[2]) ? parts[2] : "stats") as Tab;
    return { page: "game", game: parts[1], tab };
  }
  if (parts[0] === "settings") return { page: "settings", game: "", tab: "stats" };
  return { page: "overview", game: "", tab: "stats" };
}

export function go(hash: string) {
  if (location.hash !== hash) location.hash = hash;
}

export function gameView(id: string): GameView | undefined {
  return app.info?.games.find((g) => g.id === id);
}

/** 只能匯入的遊戲（異環）不提醒「該更新了」：程式沒辦法替使用者更新。 */
export function staleAware<T extends { level: string }>(game: string, f: T): T {
  return gameView(game)?.sync === "importOnly" && f.level === "stale" ? { ...f, level: "ok" } : f;
}

/** 一句話說明這款遊戲怎麼取得紀錄（總覽與「加入遊戲」用） */
export function howToGet(id: string): string {
  switch (gameView(id)?.sync) {
    case "endfieldAccount": return "加入帳號，之後一鍵更新";
    case "hoyoCache": return "遊戲裡開過紀錄頁後讀取，或匯入 UIGF／HoYo.Gacha";
    case "wuwaLog": return "讀遊戲記錄檔裡的紀錄網址，或貼上網址";
    case "arknightsAccount": return "以鷹角網路通行證加入（國服）";
    case "silverRead": return "在遊戲登入後一鍵讀取";
    case "yostarLogin": return "在程式開的 Yostar 帳號中心視窗登入（日／英／韓服）";
    case "importOnly": return "匯入其他工具的匯出檔";
    default: return "";
  }
}

let toastSeq = 0;
export function toast(text: string, kind: Toast["kind"] = "info", hint = "", ms = 4200) {
  const id = ++toastSeq;
  app.toasts.push({ id, text, hint, kind });
  setTimeout(() => dismissToast(id), kind === "err" ? Math.max(ms, 9000) : ms);
}
export function dismissToast(id: number) {
  app.toasts = app.toasts.filter((t) => t.id !== id);
}

export async function refreshAccounts() {
  app.accounts = await api.accounts();
}

/** 側欄與總覽要顯示的遊戲（照使用者排的順序） */
export function shownGames(): string[] {
  return app.games?.visible ?? LEGACY;
}

export async function refreshGames(detect = false) {
  try {
    app.games = await api.gamesState(detect);
  } catch {
    /* 清單讀不到就維持原樣（預設顯示舊的四款） */
  }
}

export async function saveGamePrefs(prefs: GamePrefs) {
  try {
    app.games = await api.setGamePrefs(prefs);
  } catch (e) {
    toast("遊戲清單沒有存到", "err", (e as Error).message);
  }
}

/** 從「加入遊戲」加進側欄（取消隱藏）。 */
export function addGame(game: string) {
  const p = app.games?.prefs ?? { order: [], hidden: [], added: [] };
  return saveGamePrefs({ ...p, hidden: p.hidden.filter((g) => g !== game), added: [...p.added.filter((g) => g !== game), game] });
}

export function hideGame(game: string) {
  const p = app.games?.prefs ?? { order: [], hidden: [], added: [] };
  return saveGamePrefs({ ...p, hidden: [...p.hidden.filter((g) => g !== game), game], added: p.added.filter((g) => g !== game) });
}

/** 在顯示中的遊戲裡上移或下移一格。 */
export function moveGame(game: string, d: -1 | 1) {
  if (!app.games) return;
  const shown = [...app.games.visible];
  const i = shown.indexOf(game);
  const j = i + d;
  if (i < 0 || j < 0 || j >= shown.length) return;
  [shown[i], shown[j]] = [shown[j], shown[i]];
  const rest = app.games.order.filter((g) => !shown.includes(g));
  return saveGamePrefs({ ...app.games.prefs, order: [...shown, ...rest] });
}

export async function refreshOverview() {
  try {
    app.overview = await api.overview();
    app.overviewError = "";
  } catch (e) {
    app.overviewError = (e as Error).message;
  }
}

/** 資料變了：帳號、總覽與各頁一起重新載入。 */
export async function bumpData() {
  app.dataVersion++;
  await Promise.all([refreshAccounts().catch(() => {}), refreshOverview(), refreshGames()]);
}

export function accountsOf(game: string): Account[] {
  return app.accounts.filter((a) => a.game === game);
}

export function currentAccountId(game: string): number {
  const list = accountsOf(game);
  const saved = app.settings.lastAccount[game];
  return list.find((a) => a.id === saved)?.id ?? list[0]?.id ?? 0;
}

export function applySettings() {
  document.documentElement.dataset.motion = app.settings.animations ? "on" : "off";
  setMotionSetting(app.settings.animations);
  applyTheme(app.settings.theme ?? "system");
}

export async function saveSettings(patch: Partial<Settings>) {
  const next = { ...app.settings, ...patch };
  app.settings = next;
  applySettings();
  try {
    app.settings = await api.setSettings(next);
  } catch (e) {
    toast("設定沒有存到", "err", (e as Error).message);
  }
}

export function selectAccount(game: string, id: number) {
  saveSettings({ lastAccount: { ...app.settings.lastAccount, [game]: id } });
}

// ───────── 名稱與圖片 ─────────

export async function loadIcons(game: string, force = false) {
  if (!force && app.icons[game]) return;
  try {
    app.icons[game] = await api.iconsStatus(game);
  } catch {
    /* 圖片只是輔助，失敗就用替代圖 */
  }
}
export const loadAllIcons = (force = false) => Promise.all(GAME_IDS.map((g) => loadIcons(g, force)));

/** 圖鑑用的遊戲：明日方舟日／英／韓服沿用台服圖鑑（同一份角色 ID）。 */
export const iconGameOf = (game: string) => gameView(game)?.iconGame || game;

export function iconSrc(game: string, itemId: string | undefined, name: string): string {
  game = iconGameOf(game);
  const st = app.icons[game];
  if (!st) return "";
  const f = (itemId && st.byId?.[itemId]) || st.byName?.[name];
  return f ? `http://llicon.localhost/${game}/${encodeURIComponent(f)}` : "";
}

/** 顯示用名稱：紀錄本身沒有名稱（或只有代號），或名稱裡沒有漢字（英文等其他語系）而圖鑑有中文名時，
 * 改用圖鑑裡的名稱（圖鑑第一個名稱是繁中）。只影響顯示，搜尋仍比對原名。 */
export function displayName(game: string, itemId: string | undefined, name: string): string {
  const fromCatalog = itemId ? app.icons[iconGameOf(game)]?.names?.[itemId] : "";
  // 紀錄是日、英、韓文（日文名也可能有漢字）：圖鑑有繁中名就一律用圖鑑的，對不到才保留原名
  if (gameView(game)?.preferCatalogName && fromCatalog) return fromCatalog;
  return pickName(name, fromCatalog, itemId);
}

export async function refreshIconInfo() {
  try {
    app.iconInfo = await api.iconsInfo();
  } catch {
    /* 只是狀態顯示，失敗就維持原樣 */
  }
}

let autoTimer: ReturnType<typeof setTimeout> | undefined;
const SIX_HOURS = 6 * 3600;

/** 自動下載圖片：問後端現在該不該抓；該抓就在背景開始。之後照後端說的時間（或最慢 6 小時）再問一次。
 *  全程不跳錯誤；沒抓到的先用名稱首字代替。 */
export async function autoIcons() {
  clearTimeout(autoTimer);
  let wait = SIX_HOURS;
  try {
    const r = await api.iconsAuto();
    if (r.reason === "off") return;
    if (!r.started && r.retryIn) wait = Math.min(SIX_HOURS, r.retryIn + 2);
  } catch {
    /* 安靜地等下一次 */
  }
  autoTimer = setTimeout(autoIcons, wait * 1000);
}

let lastIconRefresh = 0;
/** 背景下載進行中：每隔一小段時間重新讀一次圖片對照，抓到的圖就會換上去。 */
function swapInIcons() {
  const now = Date.now();
  if (now - lastIconRefresh < 1200) return;
  lastIconRefresh = now;
  loadAllIcons(true);
}

// ───────── 背景工作 ─────────

const doneHandlers: ((j: JobState) => void)[] = [];
export function onJobDone(f: (j: JobState) => void): () => void {
  doneHandlers.push(f);
  return () => {
    const i = doneHandlers.indexOf(f);
    if (i >= 0) doneHandlers.splice(i, 1);
  };
}

const waiters = new Map<number, (j: JobState) => void>();
/** 已結束的工作（失敗的工作會從清單移除；等待者晚一步才來時從這裡拿結果） */
const finished = new Map<number, JobState>();
/** 這次開啟後已經更新完成（或正在更新）的帳號：開啟時的自動更新不再重跑 */
const syncedNow = new Set<number>();
/** 發動「全部更新」時由佇列自己彙整結果，這些工作不另外跳提示 */
const quiet = new Set<number>();

function waitJob(id: number): Promise<JobState> {
  const done = finished.get(id);
  if (done) return Promise.resolve(done);
  const now = app.jobs.find((j) => j.id === id);
  if (now && !now.running) return Promise.resolve(now);
  return new Promise((res) => waiters.set(id, res));
}

export const jobAdded = (j: JobState) => j.added || Number((j.result as { added?: number } | null)?.added) || 0;

const goldKey = (acc: number, g: RecentGold) => `${acc}|${g.pool}|${g.name}|${g.gachaTs}|${g.pity}`;
function goldKeys(ov: GameOverview[] | null): Set<string> | null {
  if (!ov) return null;
  const s = new Set<string>();
  for (const g of ov) for (const a of g.accounts) for (const r of a.recent) s.add(goldKey(a.account.id, r));
  return s;
}

let revealSeq = 0;
export function pushReveal(game: string, gold: RecentGold) {
  const id = ++revealSeq;
  app.reveals.push({ id, game, gold });
  setTimeout(() => dismissReveal(id), 6500);
}
export function dismissReveal(id: number) {
  app.reveals = app.reveals.filter((r) => r.id !== id);
}

/** 更新後多了哪些出金：最多亮出 3 個（由新到舊）。 */
function revealNewGolds(before: Set<string> | null) {
  if (!before || !app.overview) return;
  const fresh: { game: string; gold: RecentGold }[] = [];
  for (const g of app.overview) for (const a of g.accounts) for (const r of a.recent) if (!before.has(goldKey(a.account.id, r))) fresh.push({ game: g.game, gold: r });
  for (const f of fresh.slice(0, 3).reverse()) pushReveal(f.game, f.gold);
}

export async function initJobs() {
  app.jobs = await api.jobsList();
  await listen<JobState>("job", async (ev) => {
    const j = ev.payload;
    const i = app.jobs.findIndex((x) => x.id === j.id);
    const wasRunning = i >= 0 ? app.jobs[i].running : true;
    if (j.kind === "icons-auto") {
      // 背景自動下載：不提示、不進工作面板；圖片抓到就換上，結束後安排下一次檢查
      if (i >= 0) app.jobs[i] = j;
      else app.jobs.push(j);
      if (j.running) swapInIcons();
      else {
        app.jobs = app.jobs.filter((x) => x.id !== j.id);
        api.jobDismiss(j.id).catch(() => {});
        await loadAllIcons(true);
        refreshIconInfo();
        if (wasRunning && !j.cancelled) autoIcons();
      }
      return;
    }
    // 這款遊戲的結果會就地顯示（總覽卡片、遊戲標頭下方）
    const inPlace = (j.kind === "sync" || j.kind === "silver") && !!j.game;
    if (i >= 0) app.jobs[i] = j;
    else {
      app.jobs.push(j);
      if (inPlace) delete app.lastResult[j.game];
    }
    if (!(wasRunning && !j.running)) return;
    finished.set(j.id, j);
    if (finished.size > 50) finished.delete(finished.keys().next().value as number);
    if (j.kind === "sync" && !j.error && !j.cancelled && j.accountId) syncedNow.add(j.accountId);
    const added = jobAdded(j);
    const ctx = { kind: j.kind, game: j.game };
    if (inPlace) {
      app.lastResult[j.game] = j.cancelled
        ? { status: "cancel", msg: "", hint: nextStep("已取消", ctx) }
        : j.error
          ? { status: "fail", msg: j.error, hint: nextStep(j.error, ctx) }
          : { status: "ok", msg: added ? `新增 ${added} 筆` : "沒有新紀錄", hint: "" };
    }
    // 每個結果只說一次：有就地說明的（更新、讀取、圖片）用短暫提示；其他失敗留在右下角的面板
    const elsewhere = inPlace || j.kind === "icons";
    if (!quiet.has(j.id)) {
      if (j.cancelled) toast(`${j.title}已取消`, "info", nextStep("已取消", ctx));
      else if (j.error && elsewhere) toast(`${j.title}沒有完成`, "err", `${j.error}\n${nextStep(j.error, ctx)}`);
      else if (!j.error && j.kind !== "icons") toast(`${j.title}完成${added ? `，新增 ${added} 筆` : "，沒有新紀錄"}`, "ok", j.warnings.length ? `有 ${j.warnings.length} 則提醒，見右下角` : "");
    }
    if (j.cancelled || (j.error && elsewhere)) {
      api.jobDismiss(j.id).catch(() => {});
      app.jobs = app.jobs.filter((x) => x.id !== j.id);
    }
    if (!j.error || added > 0 || j.kind === "icons") {
      if (j.kind === "icons" || j.kind === "go-import") await loadAllIcons(true);
      if (j.kind === "icons") refreshIconInfo();
      const before = ["sync", "silver", "manual"].includes(j.kind) && added > 0 ? goldKeys(app.overview) : null;
      await bumpData();
      revealNewGolds(before);
      // 紀錄有變（新遊戲、新角色）：看看圖鑑要不要補
      if (j.kind !== "icons") autoIcons();
    }
    doneHandlers.forEach((f) => f(j));
    waiters.get(j.id)?.(j);
    waiters.delete(j.id);
    quiet.delete(j.id);
  });
}

export const runningJob = (kind: string, game = "", accountId = 0) =>
  app.jobs.find((j) => j.running && j.kind === kind && (!game || j.game === game) && (!accountId || j.accountId === accountId));

// ───────── 更新紀錄 ─────────

/** 更新單一帳號的紀錄。白銀之城不走這裡。 */
export async function startUpdate(acc: Account) {
  try {
    await api.startSync(acc.id);
  } catch (e) {
    const m = (e as Error).message;
    toast("沒辦法開始更新", "err", `${m}\n${nextStep(m, { kind: "sync", game: acc.game })}`);
  }
}

/** 有沒有會寫入紀錄的工作在跑（圖片下載不算） */
export const writingJob = () => app.jobs.some((j) => j.running && !j.kind.startsWith("icons"));

/** 總覽的「全部更新」：一款接一款更新可以直接更新的遊戲，逐款記下結果。白銀之城不在此列。
 *  preset 是開啟時自動更新排好的計畫（auto：安靜進行，沒有新紀錄就不打擾）。 */
export async function updateAll(preset?: AutoItem[]) {
  if (app.update.running || app.upd.installing) return;
  const auto = !!preset;
  const items: UpdateItem[] = preset
    ? preset.map((p) => ({ game: p.game, accountId: p.accountId, status: p.run ? "wait" : "skip", msg: p.reason, added: 0, jobId: 0 }) as UpdateItem)
    : shownGames().map((g) => {
        const acc = accountsOf(g).find((a) => a.id === currentAccountId(g));
        const plan = updatePlan(g, !!gameView(g)?.canSync, acc);
        return { game: g, accountId: acc?.id ?? 0, status: plan.auto ? "wait" : "skip", msg: plan.reason, added: 0, jobId: 0 } as UpdateItem;
      });
  app.update = { running: true, cancelling: false, auto, items };
  for (const it of app.update.items) {
    if (it.status !== "wait") continue;
    if (app.update.cancelling) {
      it.status = "skip";
      it.msg = "已取消，沒有執行";
      continue;
    }
    // 使用者已經手動更新這個帳號：不重複
    if (runningJob("sync", it.game, it.accountId) || (auto && syncedNow.has(it.accountId))) {
      it.status = "skip";
      it.msg = "已在手動更新";
      continue;
    }
    it.status = "run";
    try {
      const id = await api.startSync(it.accountId);
      it.jobId = id;
      quiet.add(id);
      const j = await waitJob(id);
      it.added = jobAdded(j);
      if (j.cancelled) {
        it.status = "cancel";
        it.msg = "已取消";
      } else if (j.error) {
        it.status = "fail";
        it.msg = j.error;
      } else {
        it.status = "ok";
        it.msg = it.added ? `新增 ${it.added} 筆` : "沒有新紀錄";
        // 自動更新沒有新紀錄：卡片上不多說
        if (auto && !it.added) delete app.lastResult[it.game];
      }
    } catch (e) {
      it.status = "fail";
      it.msg = (e as Error).message;
      app.lastResult[it.game] = { status: "fail", msg: it.msg, hint: nextStep(it.msg, { kind: "sync", game: it.game }) };
    }
  }
  const ran = app.update.items.filter((i) => i.status !== "skip");
  const ok = ran.filter((i) => i.status === "ok");
  const bad = ran.filter((i) => i.status === "fail");
  const added = ok.reduce((a, i) => a + i.added, 0);
  app.update.running = false;
  if (auto) {
    // 安靜進行：只有新紀錄時說一聲（出金另有提示）；失敗只寫在各款卡片上
    if (added && !app.update.cancelling) toast(`開啟時自動更新：新增 ${added} 筆`, "ok");
    app.update.cancelling = false;
    return;
  }
  if (!ran.length) toast("沒有可以直接更新的遊戲", "info", "先到各遊戲的「更新與匯入」加入帳號或匯入紀錄。");
  else if (app.update.cancelling) toast("已取消更新", "info", "已寫入的紀錄都留著，再按一次會接著更新。");
  else if (!bad.length) toast(`${ok.length} 款更新完成`, "ok", added ? `共新增 ${added} 筆` : "都沒有新紀錄");
  else toast(ok.length ? `${ok.length} 款更新完成，${bad.length} 款沒有完成` : `${bad.length} 款都沒有更新成功`, "err", "原因與下一步寫在各款的卡片上。");
  app.update.cancelling = false;
}

export function cancelUpdate() {
  if (!app.update.running) return;
  app.update.cancelling = true;
  const cur = app.update.items.find((i) => i.status === "run");
  if (cur?.jobId) api.jobCancel(cur.jobId).catch(() => {});
}

export function clearResult(game: string) {
  delete app.lastResult[game];
}

// ───────── 開啟時自動更新紀錄 ─────────

/** 開啟程式、畫面顯示之後呼叫：後端排出這次要更新的帳號（每次開啟只排一次），有就在背景一款接一款更新。 */
export async function autoSyncOnLaunch() {
  if (!app.settings.autoSync) return;
  let plan: AutoItem[] = [];
  try {
    plan = await api.autoSyncPlan();
  } catch {
    return;
  }
  if (!plan.some((p) => p.run)) return;
  await updateAll(plan);
}

// ───────── 程式更新 ─────────

/** 開啟時：顯示上次更新的結果；設定開著就在背景檢查（後端控制一天最多一次）。 */
export async function initUpdater() {
  await listen<UpdateProgress>("update-progress", (ev) => (app.upd.progress = ev.payload));
  try {
    app.upd.status = await api.updateStatus();
  } catch {
    return;
  }
  const r = app.upd.status.result;
  if (r) {
    if (r.ok) toast(`已更新到 ${r.to}`, "ok", r.notes ? r.notes.slice(0, 300) : "", 9000);
    else toast(`沒有更新到 ${r.to}`, "err", r.message, 15000);
  }
  if (app.upd.status.available) app.upd.available = app.upd.status.available;
  if (app.settings.autoUpdate && app.upd.status.enabled) checkUpdate(false);
}

export async function checkUpdate(manual: boolean) {
  if (app.upd.checking) return;
  app.upd.checking = true;
  app.upd.checkMsg = "";
  try {
    const a = await api.updateCheck(manual);
    app.upd.available = a;
    if (manual) {
      app.upd.later = false;
      app.upd.checkMsg = a ? `有新版本 ${a.version}` : "已經是最新版本";
    }
    app.upd.status = await api.updateStatus().catch(() => app.upd.status);
  } catch (e) {
    // 自動檢查失敗（例如沒有網路）不打擾；手動檢查才說
    if (manual) app.upd.checkMsg = (e as Error).message;
  } finally {
    app.upd.checking = false;
  }
}

/** 為什麼現在不能更新（空字串表示可以） */
export function updateBlocker(): string {
  if (app.update.running) return "正在更新紀錄，完成後再更新程式";
  if (writingJob()) return "有更新、匯入或讀取正在進行，完成後再更新程式";
  return "";
}

export async function installUpdate() {
  if (app.upd.installing || updateBlocker()) return;
  app.upd.installing = true;
  app.upd.error = "";
  app.upd.progress = { stage: "準備中", done: 0, total: 0 };
  try {
    await api.updateInstall();
    // 成功：程式即將結束，由背景程序換上新版後重新開啟
    app.upd.progress = { stage: "重新啟動", done: 0, total: 0 };
  } catch (e) {
    app.upd.installing = false;
    app.upd.progress = null;
    app.upd.error = (e as Error).message;
  }
}

export async function skipUpdate() {
  const v = app.upd.available?.version;
  if (!v) return;
  await api.updateSkip(v).catch(() => {});
  app.upd.available = null;
}
