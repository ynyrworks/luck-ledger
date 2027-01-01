//! IPC 邊界：前端只能呼叫這裡列出的 command（同時列在 command_list.in 與 capabilities）。
//! 不在 log 或錯誤訊息中放 UID、token 或入口字串。

use crate::db::{Account, Store};
use crate::games::{self, GAME_ARKNIGHTS, GAME_ARKNIGHTS_YOSTAR, GAME_ENDFIELD, GAME_GENSHIN, GAME_HSR, GAME_ORDER, GAME_SILVER, GAME_WUWA, GAME_ZZZ};
use crate::http::RealSleep;
use crate::icons::IconCache;
use crate::jobs::{JobManager, JobState, Reporter};
use crate::shell::{self, LaunchOpts, Settings, Shot};
use crate::stats::PoolStats;
use crate::{arknights, detect, endfield, gameprefs, hoyo, imports, migrate, players, silver, trend, up, updater, wuwa, yostar};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::Emitter;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{AppHandle, Manager, State, WebviewWindow};

pub struct AppState {
    pub store: Arc<Store>,
    pub jobs: JobManager,
    pub icons: Arc<IconCache>,
    pub data_dir: PathBuf,
    pub exe_dir: PathBuf,
    pub settings: Mutex<Settings>,
    pub opts: LaunchOpts,
    pub shown: AtomicBool,
    pub started: Instant,
    /// 前端只能使用經由對話框選取或自動偵測到的路徑
    pub allowed_paths: Mutex<std::collections::HashSet<String>>,
    /// 開啟時自動更新紀錄：每次開啟程式只排一次（前端重新載入也不重跑）
    pub auto_synced: AtomicBool,
    /// 程式更新：上次檢查到的新版、上次套用的結果、是否正在更新
    pub update: Mutex<UpdateRuntime>,
    /// 本機偵測到的遊戲（每次開啟偵測一次；使用者可要求重新偵測）
    pub detected: Mutex<Option<std::collections::BTreeMap<String, detect::Detected>>>,
    /// 目前開著的 Yostar 登入視窗是哪一服
    pub yostar_login: Mutex<Option<String>>,
}

#[derive(Default)]
pub struct UpdateRuntime {
    pub available: Option<updater::Available>,
    pub result: Option<updater::ApplyResult>,
    pub installing: bool,
}

fn allow(st: &AppState, p: &str) {
    st.allowed_paths.lock().unwrap().insert(p.to_lowercase());
}

fn check_path(st: &AppState, p: &str) -> R<PathBuf> {
    if st.allowed_paths.lock().unwrap().contains(&p.to_lowercase()) {
        Ok(PathBuf::from(p))
    } else {
        Err("請先用「選擇檔案」挑選檔案".into())
    }
}

type R<T> = Result<T, String>;

fn ok() -> R<Value> {
    Ok(json!({"ok": true}))
}

// ───────── 啟動 ─────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: String,
    data_dir: String,
    settings: Settings,
    test_mode: bool,
    games: Vec<games::GameView>,
    record_count: i64,
}

#[tauri::command]
pub fn app_info(app: AppHandle, st: State<AppState>) -> R<AppInfo> {
    Ok(AppInfo {
        version: app.package_info().version.to_string(),
        data_dir: st.data_dir.to_string_lossy().into_owned(),
        settings: st.settings.lock().unwrap().clone(),
        test_mode: st.opts.test_mode(),
        games: games::game_views(),
        record_count: st.store.record_count()?,
    })
}

/// 前端第一次畫好之後呼叫：才把視窗顯示出來（避免閃白）。
#[tauri::command]
pub fn app_ready(window: WebviewWindow, st: State<AppState>) -> R<()> {
    crate::show_main(&window, &st);
    // 程式更新後的第一次啟動：告訴背景程序畫面已就緒
    if let Some(p) = &st.opts.update_ready {
        let _ = std::fs::write(p, b"ready");
    }
    if let Some(p) = &st.opts.perf_log {
        let ms = st.started.elapsed().as_millis();
        let _ = std::fs::write(p, format!("{{\"readyMs\":{ms}}}"));
    }
    Ok(())
}

#[tauri::command]
pub fn set_settings(window: WebviewWindow, settings: Settings, st: State<AppState>) -> R<Settings> {
    shell::save_json(&st.data_dir.join("settings.json"), &settings)?;
    // 標題列跟著佈景走
    let _ = window.set_theme(shell::window_theme(&settings.theme, st.opts.system_theme.as_deref()));
    *st.settings.lock().unwrap() = settings.clone();
    Ok(settings)
}

// ───────── 總覽、帳號、統計、紀錄 ─────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSummary {
    account: Account,
    total: i32,
    golds: i32,
    /// 主要卡池（排序第一的類型）目前墊抽
    main_pool: String,
    main_pity: i32,
    main_pity_max: i32,
    avg_gold: f64,
    /// 綜合評價（與統計頁上方同一個；挑選規則見 headline.rs）
    grade: Option<crate::rating::Grade>,
    luck: Option<f64>,
    /// 綜合評價取自哪個卡池
    grade_pool: String,
    /// 是不是主要的限定角色池（false＝該池樣本不足，改看別的池）
    grade_primary: bool,
    last_gold: Option<crate::stats::SixStar>,
    /// 各卡池目前墊抽（照統計頁的順序）
    pools: Vec<PoolBrief>,
    /// 最近的出金（新到舊，最多 8 筆）
    recent: Vec<RecentGold>,
    /// 最新一筆紀錄的時間（毫秒；沒有時間時為 0）
    latest_ms: i64,
}

/// 總覽用的卡池摘要：數字都直接取自統計結果，不另外計算。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolBrief {
    pool_type: String,
    name: String,
    kind: String,
    total: i32,
    six: i32,
    pity: i32,
    pity_max: i32,
    soft_start: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    featured_limit: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    since_featured: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grade: Option<crate::rating::Grade>,
    #[serde(skip_serializing_if = "Option::is_none")]
    luck: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentGold {
    #[serde(flatten)]
    gold: crate::stats::SixStar,
    pool: String,
    kind: String,
    /// 這個卡池有沒有 UP 判定（沒有就不顯示歪／不歪）
    has_up: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameOverview {
    game: String,
    accounts: Vec<AccountSummary>,
    records: i64,
}

fn summarize(acc: Account, stats: &[PoolStats], latest_ms: i64) -> AccountSummary {
    let total = stats.iter().map(|p| p.total).sum();
    let golds = stats.iter().map(|p| p.six).sum();
    let paid_with_gold: Vec<i32> = stats.iter().flat_map(|p| p.six_list.iter().filter(|s| !s.is_free).map(|s| s.pity)).collect();
    let avg_gold = if paid_with_gold.is_empty() { 0.0 } else { crate::stats::round2(paid_with_gold.iter().sum::<i32>() as f64 / paid_with_gold.len() as f64) };
    let main = stats.first();
    let last_gold = stats.iter().flat_map(|p| p.six_list.iter()).max_by(|a, b| a.gacha_ts.cmp(&b.gacha_ts)).cloned();
    let head = crate::headline::headline(stats);
    let pools = stats
        .iter()
        .map(|p| {
            let r = p.rating.as_ref().filter(|r| !r.insufficient);
            PoolBrief {
                pool_type: p.pool_type.clone(),
                name: p.name.clone(),
                kind: p.kind.clone(),
                total: p.total,
                six: p.six,
                pity: p.pity,
                pity_max: p.pity_max,
                soft_start: p.rating.as_ref().map(|r| r.soft_start).unwrap_or(0),
                featured_limit: (p.featured_limit > 0).then_some(p.featured_limit),
                since_featured: p.since_featured,
                grade: r.and_then(|r| r.grade.clone()),
                luck: r.map(|r| r.luck),
            }
        })
        .collect();
    // 最近出金：各卡池的出金清單本來就是舊到新，合併後依時間字串取最新 8 筆（同一遊戲的時間格式一致）
    let mut recent: Vec<RecentGold> = stats
        .iter()
        .flat_map(|p| p.six_list.iter().map(move |s| RecentGold { gold: s.clone(), pool: p.name.clone(), kind: p.kind.clone(), has_up: p.has_up }))
        .collect();
    recent.sort_by(|a, b| b.gold.gacha_ts.cmp(&a.gold.gacha_ts));
    recent.truncate(8);
    AccountSummary {
        account: acc,
        total,
        golds,
        main_pool: main.map(|p| p.name.clone()).unwrap_or_default(),
        main_pity: main.map(|p| p.pity).unwrap_or(0),
        main_pity_max: main.map(|p| p.pity_max).unwrap_or(0),
        avg_gold,
        grade: head.as_ref().map(|h| h.grade.clone()),
        luck: head.as_ref().map(|h| h.luck),
        grade_pool: head.as_ref().map(|h| h.pool_name.clone()).unwrap_or_default(),
        grade_primary: head.as_ref().is_some_and(|h| h.primary),
        last_gold,
        pools,
        recent,
        latest_ms,
    }
}

#[tauri::command]
pub async fn overview(st: State<'_, AppState>) -> R<Vec<GameOverview>> {
    let store = st.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let accs = store.accounts()?;
        let mut out = vec![];
        for g in GAME_ORDER {
            let mut ov = GameOverview { game: g.into(), accounts: vec![], records: 0 };
            for a in accs.iter().filter(|a| a.game == g) {
                let recs = store.pulls(a.id, "")?;
                ov.records += recs.len() as i64;
                let stats = crate::stats::account_full_stats(&store, a.id, &recs)?;
                let latest_ms = recs.iter().map(|r| r.time_ms).max().unwrap_or(0);
                ov.accounts.push(summarize(a.clone(), &stats, latest_ms));
            }
            out.push(ov);
        }
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn accounts(st: State<AppState>) -> R<Vec<Account>> {
    st.store.accounts()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountStats {
    account: Account,
    pools: Vec<PoolStats>,
    trend: trend::Trend,
    /// 綜合評價（與總覽卡片同一個）
    headline: Option<crate::headline::Headline>,
}

#[tauri::command]
pub async fn account_stats(id: i64, st: State<'_, AppState>) -> R<AccountStats> {
    let store = st.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let account = store.account(id)?;
        let recs = store.pulls(id, "")?;
        let pools = crate::stats::account_full_stats(&store, id, &recs)?;
        let headline = crate::headline::headline(&pools);
        Ok(AccountStats { account, pools, trend: trend::compute_trend(&recs), headline })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordRow {
    kind: String,
    pool_type: String,
    pool_name: String,
    name: String,
    /// 換成繁中顯示前的原始名稱（例如官方英文紀錄）；搜尋也比對它
    #[serde(skip_serializing_if = "String::is_empty")]
    alias: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    item_id: String,
    rarity: i32,
    tier: i32,
    is_free: bool,
    is_new: bool,
    gift: bool,
    gacha_ts: String,
    time_ms: i64,
    seq_id: String,
    /// 金：UP 或歪（未知時不輸出）
    #[serde(skip_serializing_if = "Option::is_none")]
    up: Option<bool>,
}

/// 新到舊。
#[tauri::command]
pub async fn records(id: i64, kind: Option<String>, st: State<'_, AppState>) -> R<Vec<RecordRow>> {
    let store = st.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let recs = store.pulls(id, kind.as_deref().unwrap_or(""))?;
        // 與統計用同一套判斷（白銀之城沒標示的五星依官方規則推定限定／非限定）
        let recs = crate::silver_kind::infer(&recs).into_owned();
        Ok(recs
            .into_iter()
            .rev()
            .map(|x| {
                let up = if x.tier == 3 {
                    if x.game == GAME_SILVER {
                        match x.item_type.as_str() {
                            "f" => Some(true),
                            "o" => Some(false),
                            _ => None,
                        }
                    } else {
                        up::resolve(&x.game, &x).filter(|u| u.info.known && u.info.has_up).map(|u| u.info.up)
                    }
                } else {
                    None
                };
                RecordRow { kind: x.kind, pool_type: x.pool_type, pool_name: x.pool_name, name: x.item_name, alias: x.orig_name, item_id: x.item_id, rarity: x.rarity, tier: x.tier, is_free: x.is_free, is_new: x.is_new, gift: x.gift, gacha_ts: x.gacha_ts, time_ms: x.time_ms, seq_id: x.seq_id, up }
            })
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn set_nickname(id: i64, nickname: String, st: State<AppState>) -> R<Value> {
    let n = nickname.trim();
    if n.chars().count() > 40 {
        return Err("暱稱最多 40 字".into());
    }
    st.store.set_nickname(id, n)?;
    ok()
}

#[tauri::command]
pub fn delete_account(id: i64, st: State<AppState>) -> R<Value> {
    st.store.delete_account(id)?;
    ok()
}

#[tauri::command]
pub fn forget_token(id: i64, st: State<AppState>) -> R<Value> {
    st.store.clear_token(id)?;
    ok()
}

// ───────── 背景工作 ─────────

#[tauri::command]
pub fn jobs_list(st: State<AppState>) -> Vec<JobState> {
    st.jobs.list()
}

#[tauri::command]
pub fn job_cancel(id: u64, st: State<AppState>) -> bool {
    st.jobs.cancel(id)
}

#[tauri::command]
pub fn job_dismiss(id: u64, st: State<AppState>) {
    st.jobs.dismiss(id)
}

/// 模擬模式（--data-dir 搭配 --simulate）：不連線、不寫資料，只照腳本回報進度與結果，
/// 讓進度、取消、失敗、離線、部分失敗等畫面能在不碰官方服務的情況下檢查。
fn sim_job(st: &AppState, mode: &str, kind: &str, title: &str, game: &str, account_id: i64) -> R<u64> {
    let (mode, kind2, game2) = (mode.to_string(), kind.to_string(), game.to_string());
    st.jobs.start(kind, title, game, account_id, move |ctx| {
        let steps: i64 = if mode == "slow" { 150 } else { 12 };
        ctx.stage("（模擬）連線中…");
        for i in 0..steps {
            if ctx.cancelled() {
                return Err("已取消".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
            if mode == "offline" && i == 2 {
                return Err(if kind2 == "icons" { crate::icons::ERR_OFFLINE.to_string() } else { "請求官方伺服器失敗：無法連線".to_string() });
            }
            if mode == "fail" && i == 4 {
                return Err("伺服器回應錯誤（HTTP 503）".into());
            }
            ctx.stage(&format!("（模擬）第 {} 頁", i + 1));
            ctx.progress(i + 1, steps);
        }
        if kind2 == "icons" {
            let partial = mode == "partial";
            if partial {
                ctx.warn("絕區零：3 張抓不到，可稍後重試");
                ctx.warn("白銀之城：連不上圖片來源（可能沒有網路）");
            }
            return Ok(json!({"games": [
                {"game": "endfield", "cached": 119, "failed": 0, "total": 119},
                {"game": "zzz", "cached": 194, "failed": if partial { 3 } else { 0 }, "total": 197},
                {"game": "hsr", "cached": 246, "failed": 0, "total": 246},
                {"game": "silverpalace", "cached": if partial { 0 } else { 20 }, "failed": 0, "total": 20, "error": if partial { crate::icons::ERR_OFFLINE } else { "" }},
            ], "simulated": true}));
        }
        if mode == "partial" {
            ctx.warn(&format!("{}：其中一個卡池同步失敗，其餘已完成", crate::db::game_name(&game2)));
        }
        Ok(json!({"added": 0, "simulated": true}))
    })
}

/// 終末地：以帳號 token 登入（加入綁定的所有角色）。
#[tauri::command]
pub fn endfield_login(provider: String, token: String, st: State<AppState>) -> R<u64> {
    if let Some(m) = st.opts.sim() {
        return sim_job(&st, m, "login", "登入終末地帳號", GAME_ENDFIELD, 0);
    }
    let store = st.store.clone();
    st.jobs.start("login", "登入終末地帳號", GAME_ENDFIELD, 0, move |ctx| {
        ctx.stage("向官方確認帳號…");
        let cancel = || ctx.cancelled();
        let n = endfield::login(&store, &provider, &token, &endfield::Endpoints::official(&provider), &cancel)?;
        Ok(json!({"roles": n}))
    })
}

/// 終末地：手動 u8 token（不保存），建立帳號後立即同步。
#[tauri::command]
pub fn endfield_manual(provider: String, server_id: String, u8_token: String, st: State<AppState>) -> R<u64> {
    if let Some(m) = st.opts.sim() {
        return sim_job(&st, m, "manual", "以 u8 token 同步", GAME_ENDFIELD, 0);
    }
    let store = st.store.clone();
    st.jobs.start("manual", "以 u8 token 同步", GAME_ENDFIELD, 0, move |ctx| {
        ctx.stage("識別角色…");
        let ep = endfield::Endpoints::official(&provider);
        let id = endfield::manual_account(&store, &provider, &server_id, &u8_token, &ep)?;
        let acc = store.account(id)?;
        let cancel = || ctx.cancelled();
        let n = endfield::sync(&store, &acc, &u8_token, &ep, ctx, &RealSleep(&cancel))?;
        Ok(json!({"accountId": id, "added": n}))
    })
}

#[tauri::command]
pub fn start_sync(id: i64, u8_token: Option<String>, data_folder: Option<String>, st: State<AppState>) -> R<u64> {
    let acc = st.store.account(id)?;
    let g = games::game_of(&acc.game).ok_or("未知的遊戲")?;
    if !g.can_sync {
        return Err(format!("{}帳號目前不支援同步，請用匯入或直讀", g.short));
    }
    if let Some(m) = st.opts.sim() {
        return sim_job(&st, m, "sync", &format!("更新{}", g.short), &acc.game, id);
    }
    let store = st.store.clone();
    let game = acc.game.clone();
    // 測試用模擬伺服器（只在隔離資料夾下有效）
    let mock = st.opts.mock().map(str::to_string);
    let mock_low = st.data_dir.join("mock-locallow");
    st.jobs.start("sync", &format!("更新{}", g.short), &game.clone(), id, move |ctx| {
        let cancel = || ctx.cancelled();
        let sl = RealSleep(&cancel);
        let n = match acc.game.as_str() {
            GAME_ENDFIELD => {
                let ep = match &mock {
                    Some(b) => endfield::Endpoints { gacha: b.clone(), as_: b.clone(), binding: b.clone(), u8: b.clone() },
                    None => endfield::Endpoints::official(&acc.provider),
                };
                endfield::sync(&store, &acc, u8_token.as_deref().unwrap_or(""), &ep, ctx, &sl)?
            }
            GAME_HSR | GAME_ZZZ | GAME_GENSHIN => {
                let local_low = if mock.is_some() { mock_low } else { user_local_low() };
                let env = hoyo::HoyoEnv { client: crate::http::client(), sleeper: &sl, base: mock.clone(), local_low };
                hoyo::sync(&store, &acc, data_folder.as_deref().unwrap_or(""), &env, ctx)?
            }
            GAME_WUWA => {
                let env = wuwa::WuwaEnv { client: crate::http::client(), sleeper: &sl, base: mock.clone() };
                wuwa::sync(&store, Some(&acc), data_folder.as_deref().unwrap_or(""), &env, ctx)?.1
            }
            GAME_ARKNIGHTS => {
                let ep = match &mock {
                    Some(b) => arknights::AkEndpoints::mock(b),
                    None => arknights::AkEndpoints::official(),
                };
                arknights::sync(&store, &acc, &ep, ctx, &sl)?
            }
            GAME_ARKNIGHTS_YOSTAR => yostar::sync_saved(&store, &acc, mock.as_deref(), &sl, ctx)?,
            _ => return Err("此遊戲不支援同步".into()),
        };
        Ok(json!({"added": n}))
    })
}

fn user_local_low() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("AppData").join("LocalLow")
}

/// 第一次更新（還沒有帳號）：原神、星鐵、絕區零讀遊戲快取；鳴潮讀記錄檔或貼上的網址。
/// 成功後依官方回傳的 uid 建立帳號。input 可以是資料夾或（鳴潮）網址，空字串表示自動找。
#[tauri::command]
pub fn start_new_sync(game: String, input: String, st: State<AppState>) -> R<u64> {
    let g = games::game_of(&game).filter(|g| g.id == game).ok_or("未知的遊戲")?;
    if !matches!(g.sync, games::SyncKind::HoyoCache | games::SyncKind::WuwaLog) {
        return Err(format!("{}要用其他方式加入", g.short));
    }
    if let Some(m) = st.opts.sim() {
        return sim_job(&st, m, "sync", &format!("更新{}", g.short), &game, 0);
    }
    let store = st.store.clone();
    let mock = st.opts.mock().map(str::to_string);
    let mock_low = st.data_dir.join("mock-locallow");
    st.jobs.start("sync", &format!("更新{}", g.short), &game.clone(), 0, move |ctx| {
        let cancel = || ctx.cancelled();
        let sl = RealSleep(&cancel);
        let (id, n) = if game == GAME_WUWA {
            let env = wuwa::WuwaEnv { client: crate::http::client(), sleeper: &sl, base: mock.clone() };
            wuwa::sync(&store, None, &input, &env, ctx)?
        } else {
            let local_low = if mock.is_some() { mock_low } else { user_local_low() };
            let env = hoyo::HoyoEnv { client: crate::http::client(), sleeper: &sl, base: mock.clone(), local_low };
            hoyo::sync_new(&store, &game, &input, &env, ctx)?
        };
        Ok(json!({"added": n, "accountId": id}))
    })
}

/// 明日方舟（國服）：以鷹角帳號 token 加入綁定的角色。
#[tauri::command]
pub fn arknights_login(token: String, st: State<AppState>) -> R<u64> {
    if let Some(m) = st.opts.sim() {
        return sim_job(&st, m, "login", "加入明日方舟帳號", GAME_ARKNIGHTS, 0);
    }
    let store = st.store.clone();
    let mock = st.opts.mock().map(str::to_string);
    st.jobs.start("login", "加入明日方舟帳號", GAME_ARKNIGHTS, 0, move |ctx| {
        ctx.stage("向官方確認帳號…");
        let cancel = || ctx.cancelled();
        let sl = RealSleep(&cancel);
        let ep = match &mock {
            Some(b) => arknights::AkEndpoints::mock(b),
            None => arknights::AkEndpoints::official(),
        };
        let ids = arknights::login(&store, &token, &ep, &sl)?;
        Ok(json!({"roles": ids.len(), "accountId": ids[0]}))
    })
}

// ───────── 明日方舟日／英／韓服：Yostar 帳號中心登入視窗 ─────────
//
// 視窗不在 capabilities 裡（只有 main 有權限），所以頁面拿不到任何 command；
// 導覽只能停在該服帳號中心，另開視窗一律擋下；WebView2 資料放在獨立資料夾。

pub const YOSTAR_LABEL: &str = "yostar-login";
pub const YOSTAR_PROFILE: &str = "WebView2-yostar";
/// 清除登入時 WebView2 還鎖著資料夾：下次開啟程式、建立任何視窗前再刪
pub const YOSTAR_CLEAR_PENDING: &str = "yostar-clear-pending";

fn yostar_base(st: &AppState, sv: yostar::Server) -> String {
    st.opts.mock().map(|m| m.trim_end_matches('/').to_string()).unwrap_or_else(|| sv.base.to_string())
}

fn yostar_window(app: &AppHandle, st: &AppState, sv: yostar::Server, url: &str, visible: bool) -> R<WebviewWindow> {
    use tauri::{WebviewUrl, WebviewWindowBuilder};
    let base = yostar_base(st, sv);
    let allow = base.clone();
    let url: tauri::Url = url.parse().map_err(|_| "網址格式錯誤".to_string())?;
    let mut b = WebviewWindowBuilder::new(app, YOSTAR_LABEL, WebviewUrl::External(url))
        .title(format!("登入 Yostar 帳號中心（{}）— 歐非手帳", sv.label))
        .inner_size(520.0, 780.0)
        .visible(visible)
        .data_directory(st.data_dir.join(YOSTAR_PROFILE))
        .on_navigation(move |u| yostar::navigation_allowed(&allow, u))
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);
    if st.opts.offscreen {
        b = b.position(-30000.0, 0.0).skip_taskbar(true);
    }
    if st.opts.no_focus || st.opts.offscreen {
        b = b.focused(false);
    }
    b.build().map_err(|e| format!("沒辦法開啟登入視窗：{e}"))
}

/// 開啟（或叫出）登入視窗。換服時先關掉舊的。
#[tauri::command]
pub async fn yostar_open(app: AppHandle, server: String, st: State<'_, AppState>) -> R<()> {
    let sv = yostar::server(&server).ok_or("不認得的伺服器")?;
    if let Some(w) = app.get_webview_window(YOSTAR_LABEL) {
        if st.yostar_login.lock().unwrap().as_deref() == Some(sv.code) {
            let _ = w.show();
            if !st.opts.no_focus && !st.opts.offscreen {
                let _ = w.set_focus();
            }
            return Ok(());
        }
        let _ = w.destroy();
    }
    let base = yostar_base(&st, sv);
    yostar_window(&app, &st, sv, &format!("{base}/"), true)?;
    *st.yostar_login.lock().unwrap() = Some(sv.code.into());
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YostarStatus {
    open: bool,
    server: Option<String>,
    /// 視窗停在帳號中心的 /user（已登入）
    logged_in: bool,
}

/// 只看視窗目前的網址（本機），不連線。
#[tauri::command]
pub fn yostar_status(app: AppHandle, st: State<AppState>) -> YostarStatus {
    let code = st.yostar_login.lock().unwrap().clone();
    let Some(w) = app.get_webview_window(YOSTAR_LABEL) else {
        return YostarStatus { open: false, server: code, logged_in: false };
    };
    let logged_in = match (code.as_deref().and_then(yostar::server), w.url()) {
        (Some(sv), Ok(u)) => yostar::looks_logged_in(&yostar_base(&st, sv), &u),
        _ => false,
    };
    YostarStatus { open: true, server: code, logged_in }
}

/// 讀取登入視窗的 cookie，確認角色、保存登入（DPAPI）並更新紀錄。成功後關掉登入視窗。
#[tauri::command]
pub async fn yostar_read(app: AppHandle, st: State<'_, AppState>) -> R<u64> {
    let code = st.yostar_login.lock().unwrap().clone().ok_or("請先開啟登入視窗")?;
    let sv = yostar::server(&code).ok_or("不認得的伺服器")?;
    if let Some(m) = st.opts.sim() {
        return sim_job(&st, m, "login", &format!("加入明日方舟（{}）", sv.label), GAME_ARKNIGHTS_YOSTAR, 0);
    }
    let w = app.get_webview_window(YOSTAR_LABEL).ok_or("登入視窗已經關閉，請重新開啟")?;
    let base = yostar_base(&st, sv);
    let api_url: tauri::Url = format!("{base}/api/user/game-list").parse().map_err(|_| "網址格式錯誤".to_string())?;
    let cookies = w.cookies_for_url(api_url).map_err(|_| "讀不到登入視窗的登入狀態".to_string())?;
    let pairs: Vec<(String, String)> = cookies.iter().map(|c| (c.name().to_string(), c.value().to_string())).collect();
    let header = yostar::cookie_header(&pairs);
    if header.is_empty() {
        return Err("還沒有登入完成：請在登入視窗登入後再按一次".into());
    }
    let store = st.store.clone();
    let h = app.clone();
    st.jobs.start("login", &format!("加入明日方舟（{}）", sv.label), GAME_ARKNIGHTS_YOSTAR, 0, move |ctx| {
        let cancel = || ctx.cancelled();
        let sl = RealSleep(&cancel);
        let api = yostar::Api { client: crate::http::client(), base, lang: sv.lang, cookie: header, sleeper: &sl, gap: std::time::Duration::from_millis(300) };
        let (id, n) = yostar::login_and_sync(&store, sv, &api, ctx)?;
        if let Some(w) = h.get_webview_window(YOSTAR_LABEL) {
            let _ = w.destroy();
        }
        Ok(json!({"accountId": id, "added": n}))
    })
}

/// 清除 Yostar 登入：關掉登入視窗、清掉保存的 cookie、刪除登入視窗的瀏覽資料。
#[tauri::command]
pub async fn yostar_clear(app: AppHandle, st: State<'_, AppState>) -> R<String> {
    for a in st.store.accounts()?.into_iter().filter(|a| a.game == GAME_ARKNIGHTS_YOSTAR) {
        st.store.clear_token(a.id)?;
    }
    let dir = st.data_dir.join(YOSTAR_PROFILE);
    if dir.exists() {
        // 開著（或暫時開一個看不見的）視窗，請 WebView2 自己清掉 cookie 與快取，再關掉
        let w = match app.get_webview_window(YOSTAR_LABEL) {
            Some(w) => Some(w),
            None => yostar_window(&app, &st, yostar::SERVERS[0], "about:blank", false).ok(),
        };
        if let Some(w) = w {
            let _ = w.clear_all_browsing_data();
            let _ = w.destroy();
        }
        *st.yostar_login.lock().unwrap() = None;
        std::thread::sleep(std::time::Duration::from_millis(500));
        if std::fs::remove_dir_all(&dir).is_err() && dir.exists() {
            let _ = std::fs::write(st.data_dir.join(YOSTAR_CLEAR_PENDING), b"1");
            return Ok("已清除保存的登入與瀏覽資料；登入視窗的資料夾會在下次開啟程式時刪除".into());
        }
    }
    let _ = std::fs::remove_file(st.data_dir.join(YOSTAR_CLEAR_PENDING));
    Ok("已清除保存的登入與登入視窗的瀏覽資料".into())
}

// ───────── 遊戲清單（顯示、順序、偵測） ─────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamesState {
    /// 全部遊戲（照使用者的順序）
    order: Vec<String>,
    /// 側欄與總覽要顯示的
    visible: Vec<String>,
    prefs: gameprefs::GamePrefs,
    detected: std::collections::BTreeMap<String, detect::Detected>,
    /// 有紀錄的遊戲
    with_records: Vec<String>,
}

fn upgraded_user(st: &AppState) -> bool {
    st.data_dir.join("settings.json").is_file() || st.store.accounts().map(|a| !a.is_empty()).unwrap_or(false)
}

fn games_state_of(st: &AppState) -> R<GamesState> {
    let prefs = gameprefs::load_or_init(&st.data_dir, upgraded_user(st));
    // 測試用的隔離資料夾不偵測這台電腦裝了什麼（截圖不會洩漏）
    let detected = if st.opts.data_dir.is_some() {
        Default::default()
    } else {
        let mut d = st.detected.lock().unwrap();
        d.get_or_insert_with(detect::detect_all).clone()
    };
    let with: std::collections::BTreeSet<String> = st.store.game_summary()?.into_iter().filter(|(_, accs, _)| *accs > 0).map(|(g, _, _)| g).collect();
    let det: std::collections::BTreeSet<String> = detected.keys().cloned().collect();
    Ok(GamesState { order: gameprefs::full_order(&prefs), visible: gameprefs::visible(&prefs, &with, &det), with_records: with.into_iter().collect(), prefs, detected })
}

#[tauri::command]
pub async fn games_state(refresh: bool, st: State<'_, AppState>) -> R<GamesState> {
    if refresh {
        *st.detected.lock().unwrap() = None;
    }
    games_state_of(&st)
}

#[tauri::command]
pub fn set_game_prefs(prefs: gameprefs::GamePrefs, st: State<AppState>) -> R<GamesState> {
    shell::save_json(&st.data_dir.join(gameprefs::FILE), &gameprefs::sanitize(prefs))?;
    games_state_of(&st)
}

/// 開啟時自動更新紀錄：這次要更新哪些帳號。每次開啟程式只回傳一次計畫，之後回傳空清單。
#[tauri::command]
pub fn auto_sync_plan(st: State<AppState>) -> R<Vec<crate::autosync::AutoItem>> {
    if st.auto_synced.swap(true, Ordering::SeqCst) {
        return Ok(vec![]);
    }
    // 測試用的隔離資料夾：只有接了模擬伺服器或模擬模式才自動更新，絕不連到真的官方伺服器
    if st.opts.data_dir.is_some() && st.opts.mock().is_none() && st.opts.sim().is_none() {
        return Ok(vec![]);
    }
    let settings = st.settings.lock().unwrap().clone();
    let accounts = st.store.accounts()?;
    Ok(crate::autosync::plan(&settings, &accounts, chrono::Local::now().naive_local()))
}

fn silver_job(st: &AppState, title: &str, pool: String, input: Option<String>) -> R<u64> {
    if let Some(m) = st.opts.sim() {
        return sim_job(st, m, "silver", title, GAME_SILVER, 0);
    }
    let store = st.store.clone();
    st.jobs.start("silver", title, GAME_SILVER, 0, move |ctx| {
        let entry = match input {
            Some(s) => s,
            None => {
                ctx.stage("在本機取得入口字串…");
                silver::oneclick_entry()?
            }
        };
        if ctx.cancelled() {
            let mut e = entry;
            silver::zeroize(&mut e);
            return Err("已取消".into());
        }
        let cancel = || ctx.cancelled();
        let sl = RealSleep(&cancel);
        let now = chrono::Utc::now;
        let env = silver::DirectEnv { client: silver::direct_client(), sleeper: &sl, base: None, now: &now, deadline: Instant::now() + std::time::Duration::from_secs(600) };
        let res = silver::read_input(&store, &env, entry, &pool, &|s| ctx.stage(s))?;
        ctx.added(*res.added.get(GAME_SILVER).unwrap_or(&0));
        serde_json::to_value(res).map_err(|e| e.to_string())
    })
}

/// 白銀：貼上完整入口字串直讀。
#[tauri::command]
pub fn silver_direct(input: String, pool: Option<String>, st: State<AppState>) -> R<u64> {
    silver_job(&st, "白銀之城直讀", pool.unwrap_or_default(), Some(input))
}

/// 白銀：一鍵本機取得後直讀。
#[tauri::command]
pub fn silver_oneclick(pool: Option<String>, st: State<AppState>) -> R<u64> {
    silver_job(&st, "白銀之城一鍵讀取", pool.unwrap_or_default(), None)
}

// ───────── 匯入、匯出 ─────────

/// 以系統對話框選檔（在 Rust 端開，前端拿不到任意路徑的讀取權）。
#[tauri::command]
pub async fn pick_file(app: AppHandle, kind: String, st: State<'_, AppState>) -> R<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app.dialog().file();
    d = match kind.as_str() {
        "uigf" => d.add_filter("UIGF JSON", &["json"]),
        "hoyo" | "go" | "tauri" => d.add_filter("SQLite 資料庫", &["db", "sqlite"]),
        "nte" => d.add_filter("異環匯出 JSON", &["json"]),
        "apurl" => d.add_filter("AP-Url 紀錄（records.json）", &["json"]),
        "csv" => d.add_filter("本程式匯出的 CSV", &["csv"]),
        "text" => d.add_filter("文字或 JSON", &["csv", "txt", "json"]),
        _ => d,
    };
    if kind == "hoyo" {
        if let Some(dir) = imports::default_hoyo_path().parent() {
            d = d.set_directory(dir);
        }
    }
    let folder = kind == "folder";
    let p = tauri::async_runtime::spawn_blocking(move || if folder { d.blocking_pick_folder() } else { d.blocking_pick_file() }).await.map_err(|e| e.to_string())?;
    let p = p.and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned());
    if let Some(p) = &p {
        allow(&st, p);
    }
    Ok(p)
}

#[tauri::command]
pub fn read_text_file(path: String, st: State<AppState>) -> R<String> {
    let p = check_path(&st, &path)?;
    let meta = std::fs::metadata(&p).map_err(|_| "找不到檔案".to_string())?;
    if meta.len() > 8 << 20 {
        return Err("檔案過大（上限 8 MB）".into());
    }
    let b = std::fs::read(&p).map_err(|_| "無法讀取檔案".to_string())?;
    String::from_utf8(b).map_err(|_| "檔案不是 UTF-8 文字".into())
}

#[tauri::command]
pub fn import_file(kind: String, path: Option<String>, st: State<AppState>) -> R<u64> {
    if let Some(p) = &path {
        check_path(&st, p)?;
    }
    let store = st.store.clone();
    let title = match kind.as_str() {
        "uigf" => "匯入 UIGF",
        "hoyo" => "匯入 HoYo.Gacha 資料庫",
        "nte" => "匯入異環紀錄",
        "apurl" => "匯入藍色星原紀錄",
        _ => return Err("未知的匯入格式".into()),
    };
    st.jobs.start("import", title, "", 0, move |ctx| {
        ctx.stage("讀取並驗證…");
        let res = match kind.as_str() {
            "uigf" => imports::import_uigf(&store, &PathBuf::from(path.ok_or("請選擇檔案")?))?,
            "nte" => imports::import_nte(&store, &PathBuf::from(path.ok_or("請選擇檔案")?))?,
            "apurl" => {
                let (res, notes) = imports::import_apurl(&store, &PathBuf::from(path.ok_or("請選擇檔案")?))?;
                for n in notes {
                    ctx.warn(&n);
                }
                res
            }
            _ => imports::import_hoyo(&store, &path.map(PathBuf::from).unwrap_or_else(imports::default_hoyo_path))?,
        };
        ctx.added(res.added.values().sum());
        serde_json::to_value(res).map_err(|e| e.to_string())
    })
}

#[tauri::command]
pub fn default_hoyo_path(st: State<AppState>) -> Option<String> {
    // 隔離（--data-dir）時不指向使用者「下載」裡的真實資料庫
    if st.opts.data_dir.is_some() {
        return None;
    }
    let p = imports::default_hoyo_path();
    let s = p.is_file().then(|| p.to_string_lossy().into_owned());
    if let Some(s) = &s {
        allow(&st, s);
    }
    s
}

#[tauri::command]
pub fn import_silver(uid: String, pool: String, text: String, pages: Option<Value>, st: State<AppState>) -> R<crate::db::ImportResult> {
    silver::import_manual(&st.store, &uid, &pool, &text, pages.as_ref())
}

/// 匯回本程式匯出的 CSV（備份還原、換電腦）到指定帳號。
#[tauri::command]
pub fn import_csv(id: i64, path: String, st: State<AppState>) -> R<crate::db::ImportResult> {
    let p = check_path(&st, &path)?;
    imports::import_backup_csv(&st.store, id, &p)
}

#[tauri::command]
pub fn import_tauri_legacy(id: i64, path: String, st: State<AppState>) -> R<Value> {
    let p = check_path(&st, &path)?;
    let n = st.store.import_tauri_legacy(id, &p)?;
    Ok(json!({"added": n}))
}

#[tauri::command]
pub fn go_candidates(st: State<AppState>) -> Vec<migrate::Candidate> {
    let c = migrate::candidates(st.opts.go_db_paths(&st.exe_dir));
    for x in &c {
        allow(&st, &x.path);
    }
    c
}

#[tauri::command]
pub async fn go_preview(path: String, st: State<'_, AppState>) -> R<Value> {
    check_path(&st, &path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(&path);
        let c = migrate::describe(&p).ok_or("找不到檔案")?;
        let pv = migrate::preview(&p)?;
        Ok(json!({"candidate": c, "preview": pv}))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 匯入 Go 版資料庫（唯讀複本），可選擇一併複製圖片快取。
#[tauri::command]
pub fn go_import(path: String, copy_icons: bool, st: State<AppState>) -> R<u64> {
    check_path(&st, &path)?;
    let store = st.store.clone();
    let icons_dir = st.icons.dir.clone();
    st.jobs.start("go-import", "匯入舊版資料庫", "", 0, move |ctx| {
        ctx.stage("複製並讀取來源（唯讀）…");
        let p = PathBuf::from(&path);
        let cancel = AtomicBool::new(false);
        let flag = &cancel;
        let progress = |d: i64, t: i64| {
            if ctx.cancelled() {
                flag.store(true, Ordering::Relaxed);
            }
            ctx.progress(d, t);
        };
        let mut rep = migrate::import_go_db(&store, &p, &cancel, &progress)?;
        if copy_icons {
            if let Some(src) = migrate::describe(&p).and_then(|c| c.icons_dir) {
                ctx.stage("複製圖片快取…");
                rep.icons_copied = migrate::copy_icons(&PathBuf::from(src), &icons_dir);
            }
        }
        ctx.added(rep.added.values().sum());
        serde_json::to_value(rep).map_err(|e| e.to_string())
    })
}

#[tauri::command]
pub async fn export_csv(app: AppHandle, id: i64, st: State<'_, AppState>) -> R<Option<Value>> {
    use tauri_plugin_dialog::DialogExt;
    let acc = st.store.account(id)?;
    let name = format!("luckledger_{}_{}.csv", acc.game, chrono::Local::now().format("%Y%m%d"));
    let d = app.dialog().file().set_file_name(&name).add_filter("CSV", &["csv"]);
    let picked = tauri::async_runtime::spawn_blocking(move || d.blocking_save_file()).await.map_err(|e| e.to_string())?;
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else { return Ok(None) };
    let store = st.store.clone();
    let p2 = path.clone();
    let n = tauri::async_runtime::spawn_blocking(move || imports::export_csv(&store, id, &p2)).await.map_err(|e| e.to_string())??;
    Ok(Some(json!({"path": path.to_string_lossy(), "count": n})))
}

// ───────── 分享卡片 ─────────

/// 前端用原始位元組（不是 JSON）送來的 PNG；先清掉中繼資料再用。
fn share_png(req: &tauri::ipc::Request<'_>) -> R<Vec<u8>> {
    match req.body() {
        tauri::ipc::InvokeBody::Raw(b) => crate::share::clean_png(b).map(|(v, _, _)| v),
        _ => Err("沒有收到圖片，請重新產生一次".into()),
    }
}

fn share_header<'a>(req: &'a tauri::ipc::Request<'_>, k: &str) -> &'a str {
    req.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("")
}

/// 下載圖片：讓使用者選位置存成 PNG。按取消回傳 None。
#[tauri::command]
pub async fn share_save(app: AppHandle, request: tauri::ipc::Request<'_>, st: State<'_, AppState>) -> R<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let png = share_png(&request)?;
    let name = crate::share::file_name(share_header(&request, "x-game"), share_header(&request, "x-layout"), &chrono::Local::now().format("%Y%m%d").to_string())?;
    let mut path = match st.opts.save_test() {
        Some("cancel") => return Ok(None),
        // 寫到不存在的資料夾：真的走一次寫入失敗
        Some("fail") => st.data_dir.join("不存在的資料夾").join(&name),
        // 資料夾：依序存成 01-預設檔名、02-…（一次跑多張截圖用）
        Some(p) if Path::new(p).is_dir() => Path::new(p).join(format!("{:02}-{name}", SAVE_TEST_N.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1)),
        Some(p) => PathBuf::from(p),
        None => {
            let d = app.dialog().file().set_title("下載分享圖片").set_file_name(&name).add_filter("PNG 圖片", &["png"]);
            let picked = tauri::async_runtime::spawn_blocking(move || d.blocking_save_file()).await.map_err(|e| e.to_string())?;
            match picked.and_then(|p| p.into_path().ok()) {
                Some(p) => p,
                None => return Ok(None),
            }
        }
    };
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
        path.as_mut_os_string().push(".png");
    }
    let p2 = path.clone();
    tauri::async_runtime::spawn_blocking(move || std::fs::write(&p2, &png)).await.map_err(|e| e.to_string())?.map_err(|e| crate::share::io_text(&e))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

static CLIPBOARD_TEST_N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static SAVE_TEST_N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 複製圖片到剪貼簿。失敗一定回傳錯誤（畫面不能顯示成功）。
#[tauri::command]
pub async fn share_copy(window: WebviewWindow, request: tauri::ipc::Request<'_>, st: State<'_, AppState>) -> R<()> {
    let png = share_png(&request)?;
    if let Some(t) = st.opts.clipboard_test() {
        if t == "fail" {
            return Err("剪貼簿正被其他程式使用，稍後再試一次".into());
        }
        // 替身：一樣轉成剪貼簿格式（確認圖片可用），再存成檔案，不碰真的剪貼簿
        let dir = PathBuf::from(t);
        let n = CLIPBOARD_TEST_N.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        return tauri::async_runtime::spawn_blocking(move || {
            crate::share::png_to_dib(&png)?;
            std::fs::write(dir.join(format!("clipboard-{n}.png")), &png).map_err(|e| format!("圖片放不進剪貼簿：{e}"))
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    let hwnd = window.hwnd().ok().map(|h| h.0 as isize);
    #[cfg(not(windows))]
    let hwnd = {
        let _ = window;
        None
    };
    tauri::async_runtime::spawn_blocking(move || crate::share::clipboard_set_png(hwnd, &png)).await.map_err(|e| e.to_string())?
}

/// 打開社群網站的發文頁。網址由固定範本組成，只帶遊戲名、成績與公開的專案網址。
#[tauri::command]
pub fn share_open(app: AppHandle, target: crate::share::Target, facts: crate::share::ShareFacts, st: State<AppState>) -> R<()> {
    use tauri_plugin_opener::OpenerExt;
    let text = crate::share::compose_text(&facts)?;
    let Some(url) = crate::share::share_url(target, &text) else { return Ok(()) };
    if !crate::share::allowed_share_url(&url) {
        return Err("這個網址不在允許清單".into());
    }
    if let Some(log) = st.opts.open_log() {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(log).map_err(|e| e.to_string())?;
        return writeln!(f, "{url}").map_err(|e| e.to_string());
    }
    app.opener().open_url(url, None::<&str>).map_err(|_| "無法開啟瀏覽器".to_string())
}

// ───────── 圖片 ─────────

#[tauri::command]
pub fn icons_status(game: String, st: State<AppState>) -> crate::icons::IconStatus {
    st.icons.status(&game)
}

/// 下載一款或多款遊戲的公開圖鑑與圖片（同時只跑一個）。請求不帶任何帳號資料。
#[tauri::command]
pub fn icons_download(games: Vec<String>, st: State<AppState>) -> R<u64> {
    let games: Vec<String> = GAME_ORDER.iter().filter(|g| games.iter().any(|x| x == *g)).map(|g| g.to_string()).collect();
    if games.is_empty() {
        return Err("沒有可下載的遊戲".into());
    }
    let title = if games.len() == 1 { format!("更新{}的圖片", crate::db::game_name(&games[0])) } else { "更新角色圖片".to_string() };
    if icons_busy(&st) {
        return Err("圖片正在下載中，等它結束就好".into());
    }
    if let Some(m) = st.opts.sim() {
        return sim_job(&st, m, "icons", &title, "", 0);
    }
    let icons = st.icons.clone();
    st.jobs.start("icons", &title, "", 0, move |ctx| {
        let client = reqwest::blocking::Client::builder().no_proxy().timeout(std::time::Duration::from_secs(30)).build().map_err(|e| e.to_string())?;
        let get = |u: &str| crate::icons::http_get(&client, u);
        let gap = |d: std::time::Duration| {
            std::thread::sleep(d);
            !ctx.cancelled()
        };
        let res = icons.download_many(&games, &get, ctx, &gap);
        if ctx.cancelled() {
            return Err("已取消（已下載的圖片會保留，再按一次會從沒抓到的接著抓）".into());
        }
        // 全部都失敗才算整個工作失敗；只有部分失敗時照常完成，逐款列在結果裡
        if !res.is_empty() && res.iter().all(|r| !r.error.is_empty()) {
            return Err(res[0].error.clone());
        }
        Ok(json!({"games": res}))
    })
}

fn icons_busy(st: &AppState) -> bool {
    st.jobs.list().iter().any(|j| j.running && (j.kind == "icons" || j.kind == "icons-auto"))
}

fn unix_now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// 有紀錄的遊戲（紀錄多的排前面）與它們紀錄裡出現過的物品。物品只在本機用來判斷圖鑑有沒有缺。
fn games_with_records(st: &AppState) -> R<Vec<crate::icons::GameItems>> {
    let mut counts: std::collections::BTreeMap<String, i64> = Default::default();
    // 共用圖鑑的遊戲（明日方舟日／英／韓服用台服圖鑑）併到圖鑑那一款
    let icon_game = |g: &str| games::game_of(g).map(|x| x.icon_game().to_string()).unwrap_or_else(|| g.to_string());
    for a in st.store.accounts()? {
        *counts.entry(icon_game(&a.game)).or_default() += a.pull_count;
    }
    let mut items: std::collections::BTreeMap<String, Vec<(String, String)>> = Default::default();
    for (g, v) in st.store.notable_items()? {
        items.entry(icon_game(&g)).or_default().extend(v);
    }
    let mut games: Vec<(String, i64)> = counts.into_iter().filter(|(_, n)| *n > 0).collect();
    games.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    Ok(games.into_iter().map(|(g, _)| (g.clone(), items.remove(&g).unwrap_or_default())).collect())
}

/// 自動下載圖片：該抓的時候在背景開始（不擋操作、不跳錯誤），不該抓就什麼都不做。
/// 只抓整份公開圖鑑裡本機還沒有的項目；請求不帶任何帳號或紀錄資料。
#[tauri::command]
pub fn icons_auto(st: State<AppState>) -> R<Value> {
    if !st.settings.lock().unwrap().auto_icons {
        return Ok(json!({"started": false, "reason": "off"}));
    }
    if icons_busy(&st) {
        return Ok(json!({"started": false, "reason": "busy"}));
    }
    let games = games_with_records(&st)?;
    let now = unix_now();
    let sources = st.opts.icon_source_paths(&st.exe_dir);
    let state = st.icons.load_auto();
    let can_import = games.iter().any(|(g, _)| st.icons.load_index(g).is_none()) && sources.iter().any(|p| crate::icons::describe_source(p).is_some());
    if st.icons.auto_plan(&state, now, &games).is_empty() && !can_import {
        return Ok(json!({"started": false, "reason": "fresh", "retryIn": st.icons.retry_in(&state, now, &games)}));
    }
    // 模擬模式：offline＝所有請求都失敗；partial＝真的下載但故意讓一部分失敗；其他模式不自動下載
    let sim = st.opts.sim().map(str::to_string);
    if matches!(sim.as_deref(), Some(m) if m != "offline" && m != "partial") {
        return Ok(json!({"started": false, "reason": "simulate"}));
    }
    let icons = st.icons.clone();
    st.jobs.start("icons-auto", "補上角色圖片", "", 0, move |ctx| {
        let client = reqwest::blocking::Client::builder().no_proxy().timeout(std::time::Duration::from_secs(30)).build().map_err(|e| e.to_string())?;
        let get = |u: &str| match sim.as_deref() {
            Some("offline") => Err(crate::icons::ERR_OFFLINE.to_string()),
            Some("partial") if u.contains("silverpalace") || (!u.ends_with(".json") && u.len().is_multiple_of(9)) => Err("下載失敗（模擬）".to_string()),
            _ => crate::icons::http_get(&client, u),
        };
        let gap = |d: std::time::Duration| {
            std::thread::sleep(d);
            !ctx.cancelled()
        };
        let out = icons.auto_run(true, now, &games, &sources, &get, ctx, &gap);
        serde_json::to_value(out).map_err(|e| e.to_string())
    })?;
    Ok(json!({"started": true}))
}

/// 圖片快取的占用空間與自動下載的狀態（設定頁用）。
#[tauri::command]
pub fn icons_info(st: State<AppState>) -> R<Value> {
    let (files, bytes) = st.icons.usage();
    let state = st.icons.load_auto();
    let games = games_with_records(&st)?;
    let now = unix_now();
    Ok(json!({
        "files": files,
        "bytes": bytes,
        "games": state.games,
        "retryIn": st.icons.retry_in(&state, now, &games),
        "now": now,
    }))
}

/// 清除圖片快取（紀錄與統計不受影響）。
#[tauri::command]
pub fn icons_clear(st: State<AppState>) -> R<Value> {
    if icons_busy(&st) {
        return Err("圖片正在下載中，先取消或等它結束".into());
    }
    Ok(json!({"removed": st.icons.clear()}))
}

/// 可直接匯入的既有圖片快取（舊版程式留下的）。
#[tauri::command]
pub fn icons_sources(st: State<AppState>) -> Vec<crate::icons::IconSource> {
    let mut out = vec![];
    for p in st.opts.icon_source_paths(&st.exe_dir) {
        if let Some(s) = crate::icons::describe_source(&p) {
            allow(&st, &s.path);
            allow(&st, &p.to_string_lossy());
            out.push(s);
        }
    }
    out
}

/// 從既有圖片快取資料夾複製進本程式（來源只讀）。
#[tauri::command]
pub async fn icons_import(path: String, st: State<'_, AppState>) -> R<Value> {
    let p = check_path(&st, &path)?;
    let icons = st.icons.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (n, src) = icons.import_from(&p)?;
        Ok(json!({"copied": n, "games": src.games, "total": src.total}))
    })
    .await
    .map_err(|e| e.to_string())?
}

// ───────── 外部連結與資料夾 ─────────

#[tauri::command]
pub fn open_external(app: AppHandle, url: String) -> R<()> {
    use tauri_plugin_opener::OpenerExt;
    if !players::allowed_external(&url) {
        return Err("這個網址不在允許清單".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|_| "無法開啟瀏覽器".to_string())
}

#[tauri::command]
pub fn open_data_dir(app: AppHandle, st: State<AppState>) -> R<()> {
    use tauri_plugin_opener::OpenerExt;
    app.opener().open_path(st.data_dir.to_string_lossy(), None::<&str>).map_err(|_| "無法開啟資料夾".to_string())
}

// ───────── 測試（只在 --shots / --perf-log 模式可用） ─────────

fn require_test(st: &AppState) -> R<()> {
    if st.opts.test_mode() {
        Ok(())
    } else {
        Err("只在測試模式可用".into())
    }
}

#[tauri::command]
pub fn test_shots(st: State<AppState>) -> R<Vec<Shot>> {
    require_test(&st)?;
    let Some(p) = &st.opts.shots else { return Ok(vec![]) };
    // 只當資料讀：欄位由前端解讀
    let b = std::fs::read(p).map_err(|e| format!("讀取截圖腳本失敗：{e}"))?;
    serde_json::from_slice(&b).map_err(|e| format!("截圖腳本格式錯誤：{e}"))
}

#[tauri::command]
pub fn test_set_size(window: WebviewWindow, width: f64, height: f64, st: State<AppState>) -> R<()> {
    require_test(&st)?;
    window.set_size(tauri::LogicalSize::new(width, height)).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn test_capture(window: WebviewWindow, file: String, st: State<'_, AppState>) -> R<()> {
    require_test(&st)?;
    let base = st.opts.shots.as_ref().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default();
    let p = base.join(&file);
    if file.contains("..") || !file.ends_with(".png") {
        return Err("檔名無效".into());
    }
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || shell::capture_png(&window, &p)).await.map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = (window, p);
        Err("只支援 Windows".into())
    }
}

/// 測試用：送一個 DevTools Protocol 指令（只允許輸入與媒體模擬兩類）。
#[tauri::command]
pub async fn test_cdp(window: WebviewWindow, method: String, params: Value, st: State<'_, AppState>) -> R<String> {
    require_test(&st)?;
    if !(method.starts_with("Input.") || method.starts_with("Emulation.")) {
        return Err("不允許的指令".into());
    }
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || shell::cdp(&window, &method, &params.to_string())).await.map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = (window, params);
        Err("只支援 Windows".into())
    }
}

#[tauri::command]
pub fn test_exit(app: AppHandle, st: State<AppState>) -> R<()> {
    require_test(&st)?;
    app.exit(0);
    Ok(())
}

pub fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rating::{grade_of, Rating};
    use crate::stats::tests::pool_for_test;

    fn pool(pool_type: &str, samples: usize, luck: f64) -> PoolStats {
        let rating = Rating { samples, luck, insufficient: samples < crate::rating::MIN_SAMPLES, grade: (samples >= crate::rating::MIN_SAMPLES).then(|| grade_of(luck)), ..Default::default() };
        pool_for_test(GAME_HSR, pool_type, Some(rating))
    }

    /// 總覽卡片的運氣與統計頁的綜合評價必須是同一個池、同一個數字。
    #[test]
    fn overview_and_stats_page_show_the_same_rating() {
        for stats in [
            vec![pool("11", 55, 60.0), pool("12", 58, 27.0)], // 角色池樣本足夠：兩邊都看角色池
            vec![pool("11", 1, 60.0), pool("12", 58, 27.0)],  // 角色池樣本不足：兩邊都改看光錐池
            vec![pool("11", 0, 0.0), pool("12", 2, 27.0)],    // 都不足：兩邊都沒有評價
        ] {
            let s = summarize(Account::default(), &stats, 0);
            let h = crate::headline::headline(&stats);
            assert_eq!(s.grade, h.as_ref().map(|x| x.grade.clone()));
            assert_eq!(s.luck, h.as_ref().map(|x| x.luck));
            assert_eq!(s.grade_pool, h.as_ref().map(|x| x.pool_name.clone()).unwrap_or_default());
            assert_eq!(s.grade_primary, h.as_ref().is_some_and(|x| x.primary));
        }
        let s = summarize(Account::default(), &[pool("11", 55, 60.0), pool("12", 58, 27.0)], 0);
        assert_eq!((s.grade_pool.as_str(), s.luck, s.grade_primary), ("角色活動躍遷", Some(60.0), true));
        let s = summarize(Account::default(), &[pool("11", 1, 60.0), pool("12", 58, 27.0)], 0);
        assert_eq!((s.grade_pool.as_str(), s.luck, s.grade_primary), ("光錐活動躍遷", Some(27.0), false));
    }
}

// ───────── 程式更新 ─────────

/// 讀出上次套用更新的結果（只顯示一次），順便清掉更新資料夾裡用過的檔案。
pub fn take_update_result(data_dir: &Path) -> Option<updater::ApplyResult> {
    let dir = updater::update_dir(data_dir);
    let p = dir.join("result.json");
    let r = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let _ = std::fs::remove_file(&p);
    // 背景程序可能還在收尾，稍後再清
    let d2 = dir.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(20));
        if let Ok(rd) = std::fs::read_dir(&d2) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name != "state.json" && name != "update.log" && name != "result.json" {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    });
    r
}

fn load_update_state(st: &AppState) -> updater::UpdateState {
    shell::load_json(&updater::update_dir(&st.data_dir).join("state.json"))
}

fn save_update_state(st: &AppState, s: &updater::UpdateState) {
    let dir = updater::update_dir(&st.data_dir);
    let _ = std::fs::create_dir_all(&dir);
    let _ = shell::save_json(&dir.join("state.json"), s);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub current: String,
    pub mode: String,
    /// 這次開啟能不能檢查（測試資料夾沒有測試來源時不能）
    pub enabled: bool,
    pub last_check: i64,
    pub skip: String,
    pub available: Option<updater::Available>,
    /// 上次套用更新的結果（只回傳一次）
    pub result: Option<updater::ApplyResult>,
    pub installing: bool,
    pub releases_page: String,
}

#[tauri::command]
pub fn update_status(app: AppHandle, st: State<AppState>) -> R<UpdateStatus> {
    let s = load_update_state(&st);
    let exe = std::env::current_exe().unwrap_or_default();
    let mut rt = st.update.lock().unwrap();
    Ok(UpdateStatus {
        current: app.package_info().version.to_string(),
        mode: updater::install_mode(&exe).into(),
        enabled: st.opts.update_source().is_some(),
        last_check: s.last_check,
        skip: s.skip,
        available: rt.available.clone(),
        result: rt.result.take(),
        installing: rt.installing,
        releases_page: updater::RELEASES_PAGE.into(),
    })
}

/// 檢查更新。manual=false 是開啟時的自動檢查：設定關閉、一天內檢查過、或使用者略過的版本都不提示。
#[tauri::command]
pub async fn update_check(manual: bool, app: AppHandle, st: State<'_, AppState>) -> R<Option<updater::Available>> {
    let Some(src) = st.opts.update_source() else {
        return if manual { Err("測試模式不檢查更新".into()) } else { Ok(None) };
    };
    let mut s = load_update_state(&st);
    let now = chrono::Utc::now().timestamp();
    if !manual {
        if !st.settings.lock().unwrap().auto_update {
            return Ok(None);
        }
        if now - s.last_check < updater::CHECK_GAP_SECS && now >= s.last_check {
            return Ok(st.update.lock().unwrap().available.clone().filter(|a| a.version != s.skip));
        }
    }
    s.last_check = now;
    save_update_state(&st, &s);
    let current = app.package_info().version.to_string();
    let mode = updater::install_mode(&std::env::current_exe().unwrap_or_default()).to_string();
    let found = tauri::async_runtime::spawn_blocking(move || updater::check(&src, &current, &mode)).await.map_err(|_| "檢查更新失敗".to_string())??;
    st.update.lock().unwrap().available = found.clone();
    Ok(found.filter(|a| manual || a.version != s.skip))
}

#[tauri::command]
pub fn update_skip(version: String, st: State<AppState>) -> R<()> {
    let mut s = load_update_state(&st);
    s.skip = version;
    save_update_state(&st, &s);
    Ok(())
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct UpdateProgress {
    stage: String,
    done: u64,
    total: u64,
}

/// 下載、驗證、備份資料庫，交給背景程序換上新版後結束程式。同步或讀取進行中不可更新。
#[tauri::command]
pub async fn update_install(app: AppHandle, st: State<'_, AppState>) -> R<()> {
    let src = st.opts.update_source().ok_or("測試模式不更新")?;
    let avail = st.update.lock().unwrap().available.clone().ok_or("請先檢查更新")?;
    let asset = avail.asset.clone().ok_or("請先檢查更新")?;
    {
        let mut rt = st.update.lock().unwrap();
        if rt.installing {
            return Err("已經在更新了".into());
        }
        st.jobs.gate.begin_update()?;
        rt.installing = true;
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string());
    let data_dir = st.data_dir.clone();
    let store = st.store.clone();
    let args = st.opts.forward.clone();
    let current = app.package_info().version.to_string();
    let app2 = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || -> R<()> {
        let exe = exe?;
        let mode = updater::install_mode(&exe);
        let exe_dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
        if !updater::can_write_dir(&exe_dir) {
            return Err(format!("程式所在的資料夾不能寫入（{}），沒辦法自動更新。請到下載頁手動下載新版：{}", exe_dir.display(), updater::RELEASES_PAGE));
        }
        let emit = |stage: &str, done: u64, total: u64| {
            let _ = app2.emit("update-progress", UpdateProgress { stage: stage.into(), done, total });
        };
        let dir = updater::update_dir(&data_dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("無法建立更新資料夾：{e}"))?;
        let name = updater::file_name_of(&asset.url).to_string();
        let dest = dir.join(&name);
        emit("下載中", 0, 0);
        let data = updater::download(&src, &current, &asset.url, &dest, &|d, t| emit("下載中", d, t))?;
        emit("驗證簽章", 0, 0);
        if let Err(e) = updater::verify_signature(&data, &asset.signature, &src.pubkey, &name, &avail.version) {
            let _ = std::fs::remove_file(&dest);
            return Err(e);
        }
        drop(data);
        emit("備份資料庫", 0, 0);
        let bdir = data_dir.join("backup");
        std::fs::create_dir_all(&bdir).map_err(|e| format!("無法建立備份資料夾：{e}"))?;
        let backup = bdir.join(format!("luck_ledger-{current}-{}.db", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        store.backup_to(&backup).map_err(|e| format!("更新前備份資料庫失敗，沒有更新：{e}"))?;
        prune_backups(&bdir, 5);
        // 背景程序用舊版的複本執行（換檔時舊版本身會被覆蓋；檔名不同，安裝程式也不會把它當成執行中的主程式）
        let helper = dir.join("LuckLedger-updater.exe");
        std::fs::copy(&exe, &helper).map_err(|e| format!("無法準備更新程式：{e}"))?;
        let plan = updater::Plan {
            pid: std::process::id(),
            mode: mode.into(),
            target_exe: exe.to_string_lossy().into_owned(),
            new_file: dest.to_string_lossy().into_owned(),
            from: current.clone(),
            to: avail.version.clone(),
            notes: avail.notes.clone(),
            args,
            data_dir: data_dir.to_string_lossy().into_owned(),
            db_file: store.path.to_string_lossy().into_owned(),
            db_backup: backup.to_string_lossy().into_owned(),
            ready_file: dir.join("ready.txt").to_string_lossy().into_owned(),
            ready_secs: 90,
        };
        let plan_path = dir.join("plan.json");
        std::fs::write(&plan_path, serde_json::to_vec(&plan).unwrap_or_default()).map_err(|e| format!("無法寫入更新計畫：{e}"))?;
        let mut cmd = std::process::Command::new(&helper);
        cmd.arg("--update-apply").arg(&plan_path);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000 | 0x0000_0200); // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
        }
        cmd.spawn().map_err(|e| format!("無法啟動更新程式：{e}"))?;
        emit("重新啟動", 0, 0);
        Ok(())
    })
    .await
    .map_err(|_| "更新失敗".to_string())
    .and_then(|r| r);
    match res {
        Ok(()) => {
            // 讓畫面顯示「重新啟動中」後再結束；背景程序會等這個程序結束才換檔
            let a = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(600));
                a.exit(0);
            });
            Ok(())
        }
        Err(e) => {
            st.update.lock().unwrap().installing = false;
            st.jobs.gate.end_update();
            Err(e)
        }
    }
}

/// 只留最新的 keep 份更新前備份
fn prune_backups(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with("luck_ledger-")).unwrap_or(false)).collect();
    v.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    while v.len() > keep {
        let _ = std::fs::remove_file(v.remove(0));
    }
}
