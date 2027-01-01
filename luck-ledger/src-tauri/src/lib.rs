//! 歐非手帳 LuckLedger 後端：Tauri 2 桌面殼 + 本機 SQLite。
//! 前後端只透過 Tauri command 溝通，不開本機 HTTP 伺服器。

// 刻意保留的寫法：移植自 Go 版的參數結構與反向排序；max/min 會把 NaN 變成邊界值（clamp 不會），與 Go 版一致。
#![allow(clippy::too_many_arguments, clippy::type_complexity, clippy::unnecessary_sort_by, clippy::manual_clamp)]

pub mod arknights;
pub mod autosync;
pub mod commands;
pub mod db;
pub mod detect;
pub mod diskcache;
pub mod dpapi;
pub mod endfield;
pub mod gameprefs;
pub mod games;
pub mod headline;
pub mod hoyo;
pub mod http;
pub mod icons;
pub mod imports;
pub mod jobs;
pub mod migrate;
pub mod players;
pub mod observed;
pub mod silver_kind;
pub mod rating;
pub mod record;
pub mod share;
pub mod shell;
pub mod silver;
pub mod silver_names;
pub mod stats;
pub mod trend;
pub mod up;
pub mod updater;
pub mod wuwa;
pub mod yostar;

use commands::AppState;
use shell::{LaunchOpts, Rect, WinState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const MIN_W: f64 = 960.0;
const MIN_H: f64 = 620.0;

fn monitors(w: &WebviewWindow) -> (Vec<Rect>, Option<Rect>) {
    let conv = |m: &tauri::Monitor| {
        let a = m.work_area();
        Rect { x: a.position.x, y: a.position.y, w: a.size.width as i32, h: a.size.height as i32 }
    };
    let all = w.available_monitors().unwrap_or_default().iter().map(conv).collect();
    let primary = w.primary_monitor().ok().flatten().map(|m| conv(&m));
    (all, primary)
}

/// 顯示主視窗（只做一次）。測試模式下放到螢幕外、不搶焦點。
pub fn show_main(w: &WebviewWindow, st: &AppState) {
    if st.shown.swap(true, Ordering::SeqCst) {
        return;
    }
    if st.opts.offscreen {
        let (mons, _) = monitors(w);
        let width = w.outer_size().map(|s| s.width as i32).unwrap_or(1400);
        let (x, y) = shell::offscreen_pos(&mons, width);
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
    #[cfg(windows)]
    if st.opts.no_focus {
        shell::show_no_activate(w);
        return;
    }
    let _ = w.show();
    let _ = w.set_focus();
}

fn restore_window(w: &WebviewWindow, st: &AppState) {
    if st.opts.offscreen || st.opts.size.is_some() {
        return;
    }
    let saved: Option<WinState> = std::fs::read(st.data_dir.join("window.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let Some(s) = saved.filter(|s| s.width > 0 && s.height > 0) else {
        let _ = w.center();
        return;
    };
    let (mons, primary) = monitors(w);
    let scale = w.scale_factor().unwrap_or(1.0);
    let min = ((MIN_W * scale) as i32, (MIN_H * scale) as i32);
    let c = shell::clamp_to_monitors(s, &mons, primary, min);
    let _ = w.set_size(PhysicalSize::new(c.width, c.height));
    let _ = w.set_position(PhysicalPosition::new(c.x, c.y));
    if c.maximized {
        let _ = w.maximize();
    }
}

fn save_window(w: &WebviewWindow, st: &AppState) {
    if st.opts.offscreen || st.opts.test_mode() {
        return;
    }
    let maximized = w.is_maximized().unwrap_or(false);
    let minimized = w.is_minimized().unwrap_or(false);
    if minimized {
        return;
    }
    let path = st.data_dir.join("window.json");
    let mut s = WinState { maximized, ..shell::load_json::<WinState>(&path) };
    if !maximized {
        if let (Ok(p), Ok(z)) = (w.outer_position(), w.inner_size()) {
            s.x = p.x;
            s.y = p.y;
            s.width = z.width;
            s.height = z.height;
        }
    }
    let _ = shell::save_json(&path, &s);
}

fn icon_protocol(icons: Arc<icons::IconCache>) -> impl Fn(tauri::UriSchemeContext<'_, tauri::Wry>, tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    move |_ctx, req| {
        let path = req.uri().path().trim_start_matches('/');
        let mut parts = path.splitn(2, '/');
        let (game, file) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let file = percent_encoding::percent_decode_str(file).decode_utf8_lossy().into_owned();
        match icons.read(game, &file) {
            Some((b, mime)) => tauri::http::Response::builder()
                .header("Content-Type", mime)
                .header("Cache-Control", "max-age=86400")
                .header("X-Content-Type-Options", "nosniff")
                .header("Access-Control-Allow-Origin", "*")
                .body(b)
                .unwrap(),
            None => tauri::http::Response::builder().status(404).body(Vec::new()).unwrap(),
        }
    }
}

pub fn run() {
    // 套用程式更新的背景程序（由舊版複本執行，不開視窗）
    let raw: Vec<String> = std::env::args().collect();
    if let Some(i) = raw.iter().position(|a| a == "--update-apply") {
        let plan = raw.get(i + 1).map(std::path::PathBuf::from).unwrap_or_default();
        std::process::exit(updater::run_apply(&plan));
    }
    let started = Instant::now();
    let opts = LaunchOpts::parse(std::env::args());
    let data_dir = opts.data_dir.clone().unwrap_or_else(shell::default_data_dir);
    let isolated = opts.data_dir.is_some();
    let icons = Arc::new(icons::IconCache { dir: data_dir.join("icons") });

    let mut builder = tauri::Builder::default();
    if !isolated {
        // 單一執行個體：第二次開啟時把既有視窗叫到前面
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_uri_scheme_protocol("llicon", icon_protocol(icons.clone()))
        .setup(move |app| {
            if shell::webview2_version().is_none() {
                use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
                app.dialog().message(shell::WEBVIEW2_MISSING).kind(MessageDialogKind::Error).title("歐非手帳").blocking_show();
                std::process::exit(1);
            }
            std::fs::create_dir_all(&data_dir).map_err(|e| format!("無法建立資料夾 {}：{e}", data_dir.display()))?;
            // 上次清除 Yostar 登入時資料夾還被鎖住：趁登入視窗還沒建立先刪掉
            if data_dir.join(commands::YOSTAR_CLEAR_PENDING).is_file() && std::fs::remove_dir_all(data_dir.join(commands::YOSTAR_PROFILE)).map(|_| true).unwrap_or(!data_dir.join(commands::YOSTAR_PROFILE).exists()) {
                let _ = std::fs::remove_file(data_dir.join(commands::YOSTAR_CLEAR_PENDING));
            }
            let store = match db::Store::open(&data_dir.join("luck_ledger.db")) {
                Ok(s) => Arc::new(s),
                Err(e) => {
                    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
                    app.dialog().message(format!("無法開啟資料庫：{e}\n\n資料夾：{}", data_dir.display())).kind(MessageDialogKind::Error).title("歐非手帳").blocking_show();
                    std::process::exit(1);
                }
            };
            let handle = app.handle().clone();
            let jobs = jobs::JobManager::new(move |s| {
                let _ = handle.emit("job", s);
            });
            let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default();
            let settings: shell::Settings = if data_dir.join("settings.json").is_file() { shell::load_json(&data_dir.join("settings.json")) } else { shell::Settings::default() };
            let opts2 = opts.clone();
            app.manage(AppState { store, jobs, icons: icons.clone(), data_dir: data_dir.clone(), exe_dir, settings: Mutex::new(settings), opts: opts.clone(), shown: AtomicBool::new(false), started, allowed_paths: Mutex::new(Default::default()), auto_synced: AtomicBool::new(false), update: Mutex::new(commands::UpdateRuntime { result: commands::take_update_result(&data_dir), ..Default::default() }), detected: Mutex::new(None), yostar_login: Mutex::new(None) });

            // 視窗底色跟著佈景，避免顯示前的一瞬間顏色不對（「跟隨系統」先用深色，前端就緒後才顯示視窗）
            let theme_pref = app.state::<AppState>().settings.lock().unwrap().theme.clone();
            let win_theme = shell::window_theme(&theme_pref, opts2.system_theme.as_deref());
            let light = win_theme == Some(tauri::Theme::Light);
            let bg = if light { tauri::webview::Color(244, 241, 234, 255) } else { tauri::webview::Color(16, 18, 22, 255) };
            let (w, h) = opts2.size.unwrap_or((1280.0, 800.0));
            let mut wb = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("歐非手帳")
                .inner_size(w, h)
                .min_inner_size(MIN_W.min(w), MIN_H.min(h))
                .visible(false)
                .background_color(bg)
                .theme(win_theme)
                .data_directory(data_dir.join("WebView2"))
                .focused(!opts2.no_focus);
            if opts2.no_focus || opts2.offscreen {
                wb = wb.skip_taskbar(true);
            }
            if opts2.offscreen {
                wb = wb.position(-30000.0, 0.0);
            }
            let win = wb.build()?;
            let st = app.state::<AppState>();
            restore_window(&win, &st);
            // 前端沒回報就緒時的保底：3 秒後一定顯示
            let w2 = win.clone();
            let h2 = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(3));
                let st = h2.state::<AppState>();
                show_main(&w2, &st);
            });
            Ok(())
        })
        .on_window_event(|w, ev| {
            if let tauri::WindowEvent::CloseRequested { .. } = ev {
                // 只記主視窗的位置與大小（Yostar 登入視窗不算）
                if w.label() != "main" {
                    return;
                }
                if let Some(ww) = w.app_handle().get_webview_window(w.label()) {
                    let st = w.app_handle().state::<AppState>();
                    save_window(&ww, &st);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::app_ready,
            commands::set_settings,
            commands::overview,
            commands::accounts,
            commands::account_stats,
            commands::records,
            commands::set_nickname,
            commands::delete_account,
            commands::forget_token,
            commands::jobs_list,
            commands::job_cancel,
            commands::job_dismiss,
            commands::endfield_login,
            commands::endfield_manual,
            commands::start_sync,
            commands::start_new_sync,
            commands::arknights_login,
            commands::yostar_open,
            commands::yostar_status,
            commands::yostar_read,
            commands::yostar_clear,
            commands::games_state,
            commands::set_game_prefs,
            commands::auto_sync_plan,
            commands::update_status,
            commands::update_check,
            commands::update_install,
            commands::update_skip,
            commands::silver_direct,
            commands::silver_oneclick,
            commands::pick_file,
            commands::read_text_file,
            commands::import_file,
            commands::default_hoyo_path,
            commands::import_silver,
            commands::import_tauri_legacy,
            commands::import_csv,
            commands::go_candidates,
            commands::go_preview,
            commands::go_import,
            commands::export_csv,
            commands::share_save,
            commands::share_copy,
            commands::share_open,
            commands::icons_status,
            commands::icons_download,
            commands::icons_sources,
            commands::icons_auto,
            commands::icons_info,
            commands::icons_clear,
            commands::icons_import,
            commands::open_external,
            commands::open_data_dir,
            commands::test_shots,
            commands::test_set_size,
            commands::test_capture,
            commands::test_cdp,
            commands::test_exit,
        ])
        .run(tauri::generate_context!())
        .expect("啟動失敗");
}
