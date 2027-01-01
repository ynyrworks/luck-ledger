// 與 Rust 端（src-tauri/src）序列化的結構對應；欄位改動時兩邊要一起改。

export interface TierView { tier: number; rank: number; label: string }
export interface CategoryView { nativeType: string; name: string; kind: string; pityMax: number }
export type SyncKind = "endfieldAccount" | "hoyoCache" | "wuwaLog" | "arknightsAccount" | "silverRead" | "yostarLogin" | "importOnly";
export type AutoMode = "default" | "afterFirstManual" | "never";
export interface GameView {
  id: string; name: string; short: string; canSync: boolean; categories: CategoryView[]; tiers: TierView[];
  /** 怎麼取得紀錄 */
  sync: SyncKind;
  /** 開啟時自動更新：預設開、使用者自己更新成功一次後才加入、不自動 */
  auto: AutoMode;
  /** 可以匯入的格式：uigf、hoyo、nte、apurl、csv（本程式匯出的 CSV） */
  imports: string[];
  /** 官方保留多久 */
  retention: string;
  hasUp: boolean;
  /** 圖片與繁中名用哪一款的圖鑑（明日方舟日／英／韓服用台服圖鑑） */
  iconGame: string;
  /** 紀錄名稱是日、英、韓文：有圖鑑繁中名就用圖鑑的 */
  preferCatalogName: boolean; rated: boolean;
}

export interface YostarStatus { open: boolean; server: string | null; loggedIn: boolean }

/** 側欄要顯示哪些遊戲（存在 games.json） */
export interface GamePrefs { order: string[]; hidden: string[]; added: string[] }
export interface Detected { game: string; how: string; path?: string }
export interface GamesState { order: string[]; visible: string[]; prefs: GamePrefs; detected: Record<string, Detected>; withRecords: string[] }

export type ThemePref = "system" | "light" | "dark";
export interface Settings {
  animations: boolean; maskUid: boolean; onboarded: boolean; lastAccount: Record<string, number>;
  theme: ThemePref; autoIcons: boolean;
  /** 開啟時自動更新紀錄（白銀之城與只能匯入的遊戲除外） */
  autoSync: boolean; autoSyncOff: string[];
  /** 自動檢查程式更新 */
  autoUpdate: boolean;
}

export interface AutoItem { game: string; accountId: number; run: boolean; reason: string }

export interface UpdateAvailable { version: string; current: string; notes: string; pubDate: string; mode: "portable" | "installed" }
export interface ApplyResult { ok: boolean; from: string; to: string; message: string; notes: string }
export interface UpdateStatus {
  current: string; mode: "portable" | "installed"; enabled: boolean; lastCheck: number; skip: string;
  available: UpdateAvailable | null; result: ApplyResult | null; installing: boolean; releasesPage: string;
}
export interface UpdateProgress { stage: string; done: number; total: number }

export interface AppInfo { version: string; dataDir: string; settings: Settings; testMode: boolean; games: GameView[]; recordCount: number }

export interface Account {
  id: number; game: string; provider: string; uid: string; roleId: string; nickname: string;
  serverId: string; serverName: string; hasToken: boolean; lastSync: string; pullCount: number;
}

export interface Grade { key: string; label: string }

export interface SixStar {
  name: string; itemId?: string; pity: number; isFree: boolean; isNew: boolean; poolName: string; gachaTs: string;
  up?: boolean; version?: string;
}

export interface WinRate {
  wins: number; trials: number; p: number; luck: number; grade?: Grade; insufficient: boolean; comment: string; source?: string; label: string;
}

export interface Rating {
  target: string; samples: number; mean: number; expected: number; softStart?: number; luck: number; grade?: Grade;
  insufficient: boolean; comment: string; basis: string; source: string; sourceDate: string; note: string;
  intervals: number[]; pmf: number[]; win?: WinRate;
  /** "window"：白銀之城的觀察期間評價（還沒出的抽數也算）；沒有時是只比較完整間隔 */
  method?: string; pulls?: number; windowNote?: string; hits?: number; expectedHits?: number; minPulls?: number; startKnown?: boolean;
  notice?: string; links?: { label: string; url: string }[];
}

export interface PlayerAvg {
  site: string; url: string; date: string; dataDate?: string; scope: string; players?: number; playersText?: string;
  pulls?: number; avgPity?: number; rate?: number; winRate?: number; winText?: string; note?: string;
}

export interface BannerCount { poolId: string; poolName: string; pulls: number; six: number }

export interface PoolStats {
  kind: string; poolType: string; name: string; total: number; paid: number; free: number; six: number; five: number; four: number;
  pity: number; pityMax: number; featuredLimit?: number; sinceFeatured?: number; avgSix: number; sixList: SixStar[]; banners: BannerCount[];
  rating?: Rating; players?: PlayerAvg[]; playersNote?: string; playersNoteUrl?: string;
  hasUp?: boolean; upCount?: number; upAvg?: number; upWinCount?: number; upWinRate?: number; upTrials?: number; upUnknown?: number;
}

export interface TrendBucket { key: string; total: number; t3: number; t2: number; t1: number; t0: number }
export interface Trend { months: TrendBucket[]; days: TrendBucket[]; unknown: number }

/** 綜合評價：總覽卡片與統計頁上方顯示的是同一個（後端 headline.rs 決定看哪個池） */
export interface Headline { poolType: string; poolName: string; grade: Grade; luck: number; primary: boolean }
export interface AccountStats { account: Account; pools: PoolStats[]; trend: Trend; headline?: Headline | null }

export interface PoolBrief {
  poolType: string; name: string; kind: string; total: number; six: number; pity: number; pityMax: number; softStart: number;
  featuredLimit?: number; sinceFeatured?: number; grade?: Grade; luck?: number;
}
export interface RecentGold extends SixStar { pool: string; kind: string; hasUp: boolean }
export interface AccountSummary {
  account: Account; total: number; golds: number; mainPool: string; mainPity: number; mainPityMax: number; avgGold: number;
  grade?: Grade; luck?: number; gradePool: string; gradePrimary: boolean; lastGold?: SixStar; pools: PoolBrief[]; recent: RecentGold[]; latestMs: number;
}
export interface GameOverview { game: string; accounts: AccountSummary[]; records: number }

export interface RecordRow {
  kind: string; poolType: string; poolName: string; name: string; alias?: string; itemId?: string; rarity: number; tier: number;
  isFree: boolean; isNew: boolean; gift: boolean; gachaTs: string; timeMs: number; seqId: string; up?: boolean;
}

export interface JobState {
  id: number; kind: string; title: string; game: string; accountId: number; stage: string; done: number; total: number;
  added: number; running: boolean; cancelled: boolean; error: string; warnings: string[]; result: unknown;
}

export interface ImportResult { added: Record<string, number>; skipped: Record<string, number> }

export interface Candidate { path: string; size: number; modified: string; hasWal: boolean; iconsDir?: string }
export interface Preview { kind?: string; accounts: Record<string, number>; records: Record<string, number> }

export interface IconStatus {
  game: string; available: boolean; source: string; home: string; note: string; cached: number; failed: number; total: number; updatedAt: string;
  byId: Record<string, string>; byName: Record<string, string>; names: Record<string, string>;
}
export interface IconSource { path: string; games: Record<string, number>; total: number }
export interface IconAutoGame { lastOk: number; lastTry: number; failures: number; lastError: string; unknownSeen: string[] }
/** 圖片快取占用與自動下載狀態 */
export interface IconInfo { files: number; bytes: number; games: Record<string, IconAutoGame>; retryIn: number | null; now: number }
export interface IconGameResult { game: string; cached: number; failed: number; total: number; error?: string }

/** 測試截圖腳本的一步（--shots）。 */
export interface Shot {
  route: string; file: string; width: number; height: number; scroll?: number;
  theme?: "light" | "dark"; motion?: boolean;
  /** 截圖前依序執行：點擊、輸入、等待、鍵盤、觸發出金動畫 */
  actions?: ShotAction[];
  /** 連續影格：不等畫面穩定，連拍 burst 張（檔名加 -01、-02…），每張間隔 burstMs */
  burst?: number; burstMs?: number;
  /** 保留目前的提示訊息（預設每張截圖前清掉） */
  keepToasts?: boolean;
}
export type ShotAction =
  | { click: string } | { fill: string; value: string } | { wait: number } | { key: string; ctrl?: boolean; alt?: boolean }
  | { focus: string } | { reveal: number } | { settings: Partial<Settings> } | { scrollTo: string } | { tab: number }
  /** 真正的鍵盤事件（經 DevTools Protocol），用來檢查 Tab 順序與焦點外框 */
  | { press: string; times?: number; shift?: boolean }
  /** 等背景工作全部結束（最多等這麼多毫秒） */
  | { waitJobs: number }
  /** 等「全部更新」或開啟時自動更新的佇列跑完（最多等這麼多毫秒） */
  | { waitUpdate: number }
  /** 模擬系統的「減少動態效果」 */
  | { reducedMotion: boolean }
  /** 等到畫面上出現符合的元件（最多等 ms 毫秒，預設 8000） */
  | { waitFor: string; ms?: number };
