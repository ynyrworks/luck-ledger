// 所有後端呼叫都走這裡（Tauri command）。pending 計數供測試截圖判斷「畫面已載入」。
import { invoke } from "@tauri-apps/api/core";
import type {
  AccountStats, AppInfo, Account, AutoItem, Candidate, GameOverview, GamePrefs, GamesState, IconInfo, IconSource, IconStatus, ImportResult, JobState, Preview, RecordRow, Settings, Shot, UpdateAvailable, UpdateStatus, YostarStatus,
} from "./types";
import type { ShareFacts } from "./sharecard";

let pending = 0;
export const pendingCount = () => pending;

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  pending++;
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw new Error(typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
  } finally {
    pending--;
  }
}

/** 傳原始位元組（圖片），不轉成 JSON 陣列；附加資訊放在標頭。 */
async function callRaw<T>(cmd: string, bytes: Uint8Array, headers: Record<string, string> = {}): Promise<T> {
  pending++;
  try {
    return await invoke<T>(cmd, bytes, { headers });
  } catch (e) {
    throw new Error(typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
  } finally {
    pending--;
  }
}

export const api = {
  appInfo: () => call<AppInfo>("app_info"),
  appReady: () => call<void>("app_ready"),
  setSettings: (settings: Settings) => call<Settings>("set_settings", { settings }),
  overview: () => call<GameOverview[]>("overview"),
  accounts: () => call<Account[]>("accounts"),
  accountStats: (id: number) => call<AccountStats>("account_stats", { id }),
  records: (id: number, kind = "") => call<RecordRow[]>("records", { id, kind }),
  setNickname: (id: number, nickname: string) => call("set_nickname", { id, nickname }),
  deleteAccount: (id: number) => call("delete_account", { id }),
  forgetToken: (id: number) => call("forget_token", { id }),
  jobsList: () => call<JobState[]>("jobs_list"),
  jobCancel: (id: number) => call<boolean>("job_cancel", { id }),
  jobDismiss: (id: number) => call<void>("job_dismiss", { id }),
  endfieldLogin: (provider: string, token: string) => call<number>("endfield_login", { provider, token }),
  endfieldManual: (provider: string, serverId: string, u8Token: string) => call<number>("endfield_manual", { provider, serverId, u8Token }),
  startSync: (id: number, u8Token = "", dataFolder = "") => call<number>("start_sync", { id, u8Token, dataFolder }),
  /** 還沒有帳號時第一次更新（原神、星鐵、絕區零、鳴潮）；input 是遊戲資料夾或（鳴潮）紀錄網址，空字串表示自動找 */
  startNewSync: (game: string, input = "") => call<number>("start_new_sync", { game, input }),
  arknightsLogin: (token: string) => call<number>("arknights_login", { token }),
  yostarOpen: (server: string) => call<void>("yostar_open", { server }),
  yostarStatus: () => call<YostarStatus>("yostar_status"),
  yostarRead: () => call<number>("yostar_read"),
  yostarClear: () => call<string>("yostar_clear"),
  gamesState: (refresh = false) => call<GamesState>("games_state", { refresh }),
  setGamePrefs: (prefs: GamePrefs) => call<GamesState>("set_game_prefs", { prefs }),
  autoSyncPlan: () => call<AutoItem[]>("auto_sync_plan"),
  updateStatus: () => call<UpdateStatus>("update_status"),
  updateCheck: (manual: boolean) => call<UpdateAvailable | null>("update_check", { manual }),
  updateInstall: () => call<void>("update_install"),
  updateSkip: (version: string) => call<void>("update_skip", { version }),
  silverDirect: (input: string, pool: string) => call<number>("silver_direct", { input, pool }),
  silverOneclick: (pool: string) => call<number>("silver_oneclick", { pool }),
  pickFile: (kind: string) => call<string | null>("pick_file", { kind }),
  readTextFile: (path: string) => call<string>("read_text_file", { path }),
  importFile: (kind: "uigf" | "hoyo" | "nte" | "apurl", path: string | null) => call<number>("import_file", { kind, path }),
  importCsv: (id: number, path: string) => call<ImportResult>("import_csv", { id, path }),
  defaultHoyoPath: () => call<string | null>("default_hoyo_path"),
  importSilver: (uid: string, pool: string, text: string, pages: unknown[] | null) => call<ImportResult>("import_silver", { uid, pool, text, pages }),
  importTauriLegacy: (id: number, path: string) => call<{ added: number }>("import_tauri_legacy", { id, path }),
  goCandidates: () => call<Candidate[]>("go_candidates"),
  goPreview: (path: string) => call<{ candidate: Candidate; preview: Preview }>("go_preview", { path }),
  goImport: (path: string, copyIcons: boolean) => call<number>("go_import", { path, copyIcons }),
  /** 分享卡片：存檔（回傳存好的路徑；按取消是 null）、複製到剪貼簿、打開社群發文頁 */
  shareSave: (png: Uint8Array, game: string, layout: string) => callRaw<string | null>("share_save", png, { "x-game": game, "x-layout": layout }),
  shareCopy: (png: Uint8Array) => callRaw<void>("share_copy", png),
  shareOpen: (target: string, facts: ShareFacts) => call<void>("share_open", { target, facts }),
  exportCsv: (id: number) => call<{ path: string; count: number } | null>("export_csv", { id }),
  iconsStatus: (game: string) => call<IconStatus>("icons_status", { game }),
  iconsDownload: (games: string[]) => call<number>("icons_download", { games }),
  iconsSources: () => call<IconSource[]>("icons_sources"),
  iconsAuto: () => call<{ started: boolean; reason?: string; retryIn?: number | null }>("icons_auto"),
  iconsInfo: () => call<IconInfo>("icons_info"),
  iconsClear: () => call<{ removed: number }>("icons_clear"),
  iconsImport: (path: string) => call<{ copied: number; games: Record<string, number>; total: number }>("icons_import", { path }),
  openExternal: (url: string) => call<void>("open_external", { url }),
  openDataDir: () => call<void>("open_data_dir"),
  testShots: () => call<Shot[]>("test_shots"),
  testSetSize: (width: number, height: number) => call<void>("test_set_size", { width, height }),
  testCapture: (file: string) => call<void>("test_capture", { file }),
  testCdp: (method: string, params: Record<string, unknown>) => call<string>("test_cdp", { method, params }),
  testExit: () => call<void>("test_exit"),
};
