//! 桌面外殼：啟動參數、使用者設定、視窗位置記憶（螢幕不存在時拉回可見範圍）、
//! 測試用的螢幕外／不取焦點啟動與 WebView2 截圖。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 命令列參數（測試與開發用；一般使用者不需要）。
#[derive(Clone, Debug, Default)]
pub struct LaunchOpts {
    /// 使用指定資料夾取代 %LOCALAPPDATA%\LuckLedger（測試用；同時停用單一執行個體）
    pub data_dir: Option<PathBuf>,
    /// 視窗放在所有螢幕之外
    pub offscreen: bool,
    /// 顯示時不搶前景焦點、不出現在工作列
    pub no_focus: bool,
    /// 初始內部尺寸（邏輯像素）
    pub size: Option<(f64, f64)>,
    /// 截圖腳本（JSON：[{route, file, width, height}]）
    pub shots: Option<PathBuf>,
    /// 啟動量測輸出檔
    pub perf_log: Option<PathBuf>,
    /// 測試用的舊版資料庫（指定 --data-dir 時不自動偵測真實路徑，只列這個）
    pub go_db: Option<PathBuf>,
    /// 測試用的既有圖片快取資料夾（指定 --data-dir 時不自動偵測真實路徑，只列這個）
    pub icons_from: Option<PathBuf>,
    /// 模擬模式（只在 --data-dir 隔離時有效）：所有會連線的工作改跑假流程，不碰網路也不寫資料。
    /// 值：ok、fail、offline、partial、slow
    pub simulate: Option<String>,
    /// 測試用：把「系統佈景」當成 light 或 dark（檢查「跟隨系統」用）
    pub system_theme: Option<String>,
    /// 測試用的模擬官方伺服器（http://127.0.0.1:埠；只在 --data-dir 隔離時有效）：
    /// 更新紀錄時終末地與米哈遊的請求都改送到這裡，遊戲資料夾也只在隔離資料夾裡找。
    pub mock_base: Option<String>,
    /// 程式更新：新版畫面就緒時寫入這個檔案（由套用更新的背景程序帶入）
    pub update_ready: Option<PathBuf>,
    /// 測試用更新來源（只在 --data-dir 隔離時有效，且只接受 http://127.0.0.1）
    pub update_test_base: Option<String>,
    /// 測試用更新公鑰檔
    pub update_test_pubkey: Option<PathBuf>,
    /// 測試用剪貼簿替身（只在 --data-dir 隔離時有效）：資料夾＝把要複製的圖片存成 clipboard-N.png；fail＝一律複製失敗
    pub clipboard_test: Option<String>,
    /// 測試用存檔替身（只在 --data-dir 隔離時有效）：檔案路徑＝不開對話框直接存到這裡；既有資料夾＝依序存成 01-預設檔名…；cancel＝當作按取消；fail＝寫入失敗
    pub save_test: Option<String>,
    /// 測試用（只在 --data-dir 隔離時有效）：要打開的分享網址改成逐行寫進這個檔案，不開瀏覽器
    pub open_log: Option<PathBuf>,
    /// 原始參數（重新啟動時沿用；不含 --update-ready）
    pub forward: Vec<String>,
}

impl LaunchOpts {
    pub fn parse(args: impl Iterator<Item = String>) -> LaunchOpts {
        let mut o = LaunchOpts::default();
        let all: Vec<String> = args.skip(1).collect();
        let mut skip_next = false;
        for a in &all {
            if skip_next {
                skip_next = false;
                continue;
            }
            if a == "--update-ready" {
                skip_next = true;
                continue;
            }
            if a.starts_with("--update-ready=") {
                continue;
            }
            o.forward.push(a.clone());
        }
        let mut it = all.into_iter();
        while let Some(a) = it.next() {
            let (k, inline) = match a.split_once('=') {
                Some((k, v)) => (k.to_string(), Some(v.to_string())),
                None => (a.clone(), None),
            };
            let val = |it: &mut dyn Iterator<Item = String>| inline.clone().or_else(|| it.next());
            match k.as_str() {
                "--data-dir" => o.data_dir = val(&mut it).map(PathBuf::from),
                "--offscreen" => o.offscreen = true,
                "--no-focus" => o.no_focus = true,
                "--size" => {
                    o.size = val(&mut it).and_then(|v| {
                        let (w, h) = v.split_once(['x', 'X'])?;
                        Some((w.parse().ok()?, h.parse().ok()?))
                    })
                }
                "--shots" => o.shots = val(&mut it).map(PathBuf::from),
                "--perf-log" => o.perf_log = val(&mut it).map(PathBuf::from),
                "--go-db" => o.go_db = val(&mut it).map(PathBuf::from),
                "--icons-from" => o.icons_from = val(&mut it).map(PathBuf::from),
                "--simulate" => o.simulate = val(&mut it),
                "--system-theme" => o.system_theme = val(&mut it),
                "--mock-base" => o.mock_base = val(&mut it),
                "--update-ready" => o.update_ready = val(&mut it).map(PathBuf::from),
                "--update-test-base" => o.update_test_base = val(&mut it),
                "--update-test-pubkey" => o.update_test_pubkey = val(&mut it).map(PathBuf::from),
                "--clipboard-test" => o.clipboard_test = val(&mut it),
                "--save-test" => o.save_test = val(&mut it),
                "--open-log" => o.open_log = val(&mut it).map(PathBuf::from),
                _ => {}
            }
        }
        o
    }

    pub fn test_mode(&self) -> bool {
        self.shots.is_some() || self.perf_log.is_some()
    }

    /// 分享的測試替身（剪貼簿、存檔、開網址）只在隔離資料夾下生效。
    pub fn clipboard_test(&self) -> Option<&str> {
        self.data_dir.as_ref().and(self.clipboard_test.as_deref())
    }
    pub fn save_test(&self) -> Option<&str> {
        self.data_dir.as_ref().and(self.save_test.as_deref())
    }
    pub fn open_log(&self) -> Option<&Path> {
        self.data_dir.as_ref().and(self.open_log.as_deref())
    }

    /// 模擬模式只在隔離資料夾下生效，避免正式使用時誤開。
    pub fn sim(&self) -> Option<&str> {
        self.data_dir.as_ref().and(self.simulate.as_deref())
    }

    /// 模擬伺服器只在隔離資料夾下生效，而且只接受本機位址。
    pub fn mock(&self) -> Option<&str> {
        self.data_dir.as_ref()?;
        self.mock_base.as_deref().filter(|b| b.starts_with("http://127.0.0.1:"))
    }

    /// 程式更新的來源：正式使用固定是 GitHub；隔離資料夾（測試）只能用本機的測試來源，沒有就不檢查。
    pub fn update_source(&self) -> Option<crate::updater::Source> {
        if self.data_dir.is_none() {
            return Some(crate::updater::Source::official());
        }
        crate::updater::Source::test(self.update_test_base.as_deref()?, self.update_test_pubkey.as_deref()?)
    }

    /// 要偵測的既有圖片快取（舊版程式的 cache\icons）。隔離時只列 --icons-from。
    pub fn icon_source_paths(&self, exe_dir: &std::path::Path) -> Vec<PathBuf> {
        if self.data_dir.is_some() {
            return self.icons_from.iter().cloned().collect();
        }
        // 只看程式旁邊（把本程式放進舊版資料夾時）；其他位置請用「從資料夾匯入」自己選
        vec![exe_dir.join("cache").join("icons")]
    }

    /// 要偵測的舊版資料庫位置。隔離（--data-dir）時絕不碰預設的真實資料夾。
    pub fn go_db_paths(&self, exe_dir: &std::path::Path) -> Vec<PathBuf> {
        if self.data_dir.is_some() {
            return self.go_db.iter().cloned().collect();
        }
        // 不寫死任何人的本機路徑；舊版放在別處時用「選擇檔案」
        vec![exe_dir.join("data").join("endfield_gacha_go.db")]
    }
}

pub fn default_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("LuckLedger")
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// 介面動畫（關閉時也會停用圖表過場）
    pub animations: bool,
    /// 預設遮蔽 UID
    pub mask_uid: bool,
    /// 已看過首次啟動導引
    pub onboarded: bool,
    /// 各遊戲上次選的帳號
    pub last_account: std::collections::BTreeMap<String, i64>,
    /// 佈景：system（跟隨系統）、light、dark
    pub theme: String,
    /// 自動在背景下載公開圖鑑與圖片（預設開）
    pub auto_icons: bool,
    /// 開啟程式時自動更新紀錄（終末地、絕區零、星穹鐵道；預設開）
    pub auto_sync: bool,
    /// 個別關閉開啟時自動更新的遊戲
    pub auto_sync_off: Vec<String>,
    /// 自動檢查程式更新（一天最多一次；預設開）
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { animations: true, mask_uid: true, onboarded: false, last_account: Default::default(), theme: "system".into(), auto_icons: true, auto_sync: true, auto_sync_off: vec![], auto_update: true }
    }
}

/// 視窗（標題列與網頁的 prefers-color-scheme）要用的佈景：設定是淺色或深色時固定，跟隨系統時交給系統。
/// 測試可用 --system-theme 指定「系統」是哪一種。
pub fn window_theme(setting: &str, system_override: Option<&str>) -> Option<tauri::Theme> {
    let pick = |s: &str| match s {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    };
    pick(setting).or_else(|| system_override.and_then(pick))
}

pub fn load_json<T: for<'de> Deserialize<'de> + Default>(p: &Path) -> T {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_json<T: Serialize>(p: &Path, v: &T) -> Result<(), String> {
    let b = serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, b).map_err(|e| format!("寫入設定失敗：{e}"))?;
    std::fs::rename(&tmp, p).map_err(|e| format!("寫入設定失敗：{e}"))
}

/// 視窗位置（實體像素）。
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WinState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// 把存下來的視窗位置夾回目前的螢幕：
/// 標題列至少要有一塊（寬 120、高 40）落在某個螢幕的工作區內，否則置中到主螢幕；
/// 尺寸大於該螢幕時縮小到螢幕內。
pub fn clamp_to_monitors(s: WinState, monitors: &[Rect], primary: Option<Rect>, min: (i32, i32)) -> WinState {
    let (w, h) = (s.width as i32, s.height as i32);
    let title = Rect { x: s.x + 8, y: s.y, w: (w - 16).clamp(1, 120), h: 40 };
    let hit = monitors.iter().find(|m| {
        let ix = (title.x + title.w).min(m.x + m.w) - title.x.max(m.x);
        let iy = (title.y + title.h).min(m.y + m.h) - title.y.max(m.y);
        ix >= title.w.min(60) && iy >= 20
    });
    let target = match hit.or(primary.as_ref()).or(monitors.first()) {
        Some(m) => *m,
        None => return s,
    };
    let nw = w.min(target.w).max(min.0.min(target.w));
    let nh = h.min(target.h).max(min.1.min(target.h));
    let (mut nx, mut ny) = (s.x, s.y);
    if hit.is_none() {
        nx = target.x + (target.w - nw) / 2;
        ny = target.y + (target.h - nh) / 2;
    } else {
        nx = nx.clamp(target.x - nw + 120, target.x + target.w - 120);
        ny = ny.clamp(target.y, target.y + target.h - 40);
    }
    WinState { x: nx, y: ny, width: nw as u32, height: nh as u32, maximized: s.maximized }
}

/// 螢幕外座標：所有螢幕最左側再往左。
pub fn offscreen_pos(monitors: &[Rect], width: i32) -> (i32, i32) {
    let left = monitors.iter().map(|m| m.x).min().unwrap_or(0);
    (left - width - 400, 0)
}

/// 截圖腳本的一步；欄位由前端解讀（route、file、width、height、scroll、theme、actions、burst…）。
pub type Shot = serde_json::Value;

/// WebView2 截圖（PNG），只截網頁內容，不需要視窗在螢幕上或取得焦點。
#[cfg(windows)]
pub fn capture_png(window: &tauri::WebviewWindow, path: &Path) -> Result<(), String> {
    use std::sync::mpsc;
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
    use webview2_com::CapturePreviewCompletedHandler;
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{STGM_CREATE, STGM_READWRITE};
    use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;

    let (tx, rx) = mpsc::channel::<Result<(), String>>();
    let p = path.to_path_buf();
    window
        .with_webview(move |wv| {
            let run = || -> Result<(), String> {
                unsafe {
                    let core = wv.controller().CoreWebView2().map_err(|e| e.to_string())?;
                    let stream = SHCreateStreamOnFileEx(&HSTRING::from(p.as_os_str()), (STGM_CREATE | STGM_READWRITE).0, 0x80, true, None).map_err(|e| e.to_string())?;
                    let tx2 = tx.clone();
                    let keep = stream.clone();
                    let handler = CapturePreviewCompletedHandler::create(Box::new(move |res| {
                        drop(keep);
                        let _ = tx2.send(res.map_err(|e| e.to_string()));
                        Ok(())
                    }));
                    core.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &handler).map_err(|e| e.to_string())?;
                }
                Ok(())
            };
            if let Err(e) = run() {
                let _ = tx.send(Err(e));
            }
        })
        .map_err(|e| e.to_string())?;
    rx.recv_timeout(std::time::Duration::from_secs(20)).map_err(|_| "截圖逾時".to_string())?
}

/// 測試用：透過 WebView2 的 DevTools Protocol 送指令（例如真正的鍵盤事件、模擬「減少動態效果」）。
/// 不需要視窗在前景或取得焦點。
#[cfg(windows)]
pub fn cdp(window: &tauri::WebviewWindow, method: &str, params: &str) -> Result<String, String> {
    use std::sync::mpsc;
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows::core::HSTRING;

    let (tx, rx) = mpsc::channel::<Result<String, String>>();
    let (m, p) = (HSTRING::from(method), HSTRING::from(params));
    window
        .with_webview(move |wv| {
            let run = || -> Result<(), String> {
                unsafe {
                    let core = wv.controller().CoreWebView2().map_err(|e| e.to_string())?;
                    let tx2 = tx.clone();
                    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |res, json| {
                        let _ = tx2.send(res.map(|_| json).map_err(|e| e.to_string()));
                        Ok(())
                    }));
                    core.CallDevToolsProtocolMethod(&m, &p, &handler).map_err(|e| e.to_string())?;
                }
                Ok(())
            };
            if let Err(e) = run() {
                let _ = tx.send(Err(e));
            }
        })
        .map_err(|e| e.to_string())?;
    rx.recv_timeout(std::time::Duration::from_secs(10)).map_err(|_| "DevTools 指令逾時".to_string())?
}

/// 顯示視窗但不啟用（不搶前景焦點）。
#[cfg(windows)]
pub fn show_no_activate(window: &tauri::WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
    if let Ok(h) = window.hwnd() {
        unsafe {
            let _ = ShowWindow(HWND(h.0 as _), SW_SHOWNOACTIVATE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M1: Rect = Rect { x: 0, y: 0, w: 1920, h: 1040 };
    const M2: Rect = Rect { x: 1920, y: 0, w: 1280, h: 984 };

    #[test]
    fn share_test_doubles_need_isolated_dir() {
        let a = |v: &[&str]| LaunchOpts::parse(v.iter().map(|s| s.to_string()));
        let o = a(&["x", "--clipboard-test", "fail", "--save-test", "cancel", "--open-log", "o.txt"]);
        assert_eq!((o.clipboard_test(), o.save_test(), o.open_log()), (None, None, None), "沒有 --data-dir 時一律無效");
        let o = a(&["x", "--data-dir", "C:\\t", "--clipboard-test=fail", "--save-test", "cancel", "--open-log", "o.txt"]);
        assert_eq!((o.clipboard_test(), o.save_test(), o.open_log()), (Some("fail"), Some("cancel"), Some(Path::new("o.txt"))));
    }

    #[test]
    fn args() {
        let o = LaunchOpts::parse(["x", "--data-dir", "C:\\t", "--offscreen", "--size=1366x768", "--shots", "s.json"].iter().map(|s| s.to_string()));
        assert_eq!(o.data_dir, Some(PathBuf::from("C:\\t")));
        assert!(o.offscreen && !o.no_focus);
        assert_eq!(o.size, Some((1366.0, 768.0)));
        assert!(o.test_mode());
        // 隔離模式不偵測真實資料夾
        assert!(o.go_db_paths(std::path::Path::new("C:\\app")).is_empty());
        let o2 = LaunchOpts::parse(["x", "--data-dir", "C:\\t", "--go-db", "C:\\f.db"].iter().map(|s| s.to_string()));
        assert_eq!(o2.go_db_paths(std::path::Path::new("C:\\app")), vec![PathBuf::from("C:\\f.db")]);
        assert_eq!(LaunchOpts::default().go_db_paths(std::path::Path::new("C:\\app")), vec![PathBuf::from("C:\\app\\data\\endfield_gacha_go.db")], "不寫死任何人的本機路徑");
        // 圖片快取來源與模擬模式也只在隔離時走測試路徑
        assert!(o.icon_source_paths(std::path::Path::new("C:\\app")).is_empty());
        let o3 = LaunchOpts::parse(["x", "--data-dir", "C:\\t", "--icons-from", "C:\\i", "--simulate", "offline"].iter().map(|s| s.to_string()));
        assert_eq!(o3.icon_source_paths(std::path::Path::new("C:\\app")), vec![PathBuf::from("C:\\i")]);
        assert_eq!(o3.sim(), Some("offline"));
        let o4 = LaunchOpts::parse(["x", "--simulate", "ok"].iter().map(|s| s.to_string()));
        assert_eq!(o4.sim(), None, "沒有 --data-dir 時不可進入模擬模式");
        let o5 = LaunchOpts::parse(["x", "--mock-base", "http://127.0.0.1:9"].iter().map(|s| s.to_string()));
        assert_eq!(o5.mock(), None, "沒有 --data-dir 時不可改連模擬伺服器");
        let o6 = LaunchOpts::parse(["x", "--data-dir", "C:\\t", "--mock-base", "https://evil.example"].iter().map(|s| s.to_string()));
        assert_eq!(o6.mock(), None, "只接受本機位址");
        let o7 = LaunchOpts::parse(["x", "--data-dir", "C:\\t", "--mock-base=http://127.0.0.1:9"].iter().map(|s| s.to_string()));
        assert_eq!(o7.mock(), Some("http://127.0.0.1:9"));
        let o8 = LaunchOpts::parse(["x", "--data-dir", "C:\\t", "--update-ready", "C:\\r.txt", "--offscreen"].iter().map(|s| s.to_string()));
        assert_eq!(o8.forward, vec!["--data-dir", "C:\\t", "--offscreen"], "重新啟動時不帶就緒檔參數");
        assert!(o8.update_source().is_none(), "測試資料夾沒有測試來源時不檢查更新");
        assert!(LaunchOpts::parse(["x"].iter().map(|s| s.to_string())).update_source().is_some_and(|s| !s.local_test));
        assert_eq!(window_theme("light", Some("dark")), Some(tauri::Theme::Light));
        assert_eq!(window_theme("system", Some("dark")), Some(tauri::Theme::Dark));
        assert_eq!(window_theme("system", None), None);
    }

    #[test]
    fn clamp() {
        let on = WinState { x: 100, y: 100, width: 1200, height: 800, maximized: false };
        assert_eq!(clamp_to_monitors(on, &[M1, M2], Some(M1), (900, 600)), on);
        // 第二螢幕拔掉：置中回主螢幕
        let gone = WinState { x: 2500, y: 100, width: 1200, height: 800, maximized: false };
        let r = clamp_to_monitors(gone, &[M1], Some(M1), (900, 600));
        assert_eq!((r.x, r.y), ((1920 - 1200) / 2, (1040 - 800) / 2));
        // 太大：縮到螢幕內
        let big = WinState { x: 0, y: 0, width: 4000, height: 3000, maximized: false };
        let r = clamp_to_monitors(big, &[M1], Some(M1), (900, 600));
        assert_eq!((r.width, r.height), (1920, 1040));
        // 標題列跑到螢幕上方外
        let up = WinState { x: 100, y: -500, width: 1200, height: 800, maximized: false };
        assert_eq!(clamp_to_monitors(up, &[M1], Some(M1), (900, 600)).y, (1040 - 800) / 2);
        assert!(offscreen_pos(&[M1, M2], 1366).0 + 1366 < 0);
    }
}

/// 這台電腦可用的 WebView2 Runtime 版本；沒有安裝時回傳 None。
/// 免安裝版不會自動安裝 WebView2，缺少時要先告訴使用者，而不是直接閃退。
#[cfg(windows)]
pub fn webview2_version() -> Option<String> {
    use webview2_com::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString;
    let mut v = windows_core::PWSTR::null();
    unsafe { GetAvailableCoreWebView2BrowserVersionString(windows_core::PCWSTR::null(), &mut v) }.ok()?;
    if v.is_null() {
        return None;
    }
    let s = unsafe { v.to_string() }.ok();
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(v.0 as *const _)) };
    s.filter(|s| !s.is_empty())
}

#[cfg(not(windows))]
pub fn webview2_version() -> Option<String> {
    Some(String::new())
}

pub const WEBVIEW2_MISSING: &str = "這台電腦沒有安裝 Microsoft Edge WebView2 Runtime，歐非手帳需要它來顯示畫面。\n\n\
Windows 11 已內建；Windows 10 請到微軟官網搜尋「WebView2 Runtime」下載「常青版啟動程式」安裝，\n\
或改用安裝版（LuckLedger_x.y.z_x64-setup.exe），安裝時會自動補上。\n\n\
https://developer.microsoft.com/microsoft-edge/webview2/";

#[cfg(all(test, windows))]
mod webview2_tests {
    #[test]
    fn detects_runtime_and_missing_runtime() {
        // 這台開發機有 WebView2；指到空資料夾時模擬「沒有安裝」
        assert!(super::webview2_version().is_some());
        let empty = tempfile::tempdir().unwrap();
        std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", empty.path());
        let missing = super::webview2_version();
        std::env::remove_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER");
        assert_eq!(missing, None);
    }
}
