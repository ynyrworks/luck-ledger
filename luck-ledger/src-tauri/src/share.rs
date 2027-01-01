//! 分享卡片：存成 PNG、複製到剪貼簿、打開社群網站的發文頁。
//!
//! 卡片圖片由前端用 Canvas 畫好後整張傳進來，這裡只做三件事：
//! 1. 清掉 PNG 裡所有文字與中繼資料區塊（只留畫面需要的區塊），圖片裡不會有路徑、帳號或時間戳記；
//! 2. 存檔或放進剪貼簿（放完會再確認剪貼簿裡真的有圖片，沒有就回報失敗）；
//! 3. 用固定範本組出分享文字與網址。範本只接受遊戲代號、幾個數字與評價名稱，不接受任意文字，
//!    所以分享網址裡只會有「遊戲名、成績、公開的專案網址」；只打開白名單裡的 https 主機。
//!
//! 不登入、不代替使用者發文、不上傳圖片、不需要任何社群的金鑰。

use crate::games::{self, GAME_ORDER};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};

/// 分享文字裡帶的公開專案網址（唯一會出現在分享網址裡的連結）。
pub const PROJECT_URL: &str = "https://github.com/ynyrworks/luck-ledger";
/// 單張圖片上限（直式 1080×1920 的 PNG 通常 1～3 MB）。
pub const MAX_PNG: usize = 40 * 1024 * 1024;
/// 長寬上限（像素）。
pub const MAX_SIDE: u32 = 4096;

/// 分享網址允許的主機（只用 https）。
pub const SHARE_HOSTS: [&str; 4] = ["x.com", "www.threads.com", "social-plugins.line.me", "www.facebook.com"];

/// 可以出現在分享文字裡的評價名稱（與 rating::grade_of 一致）。
const GRADES: [&str; 7] = ["歐皇", "歐洲人", "小歐", "平均水準", "小非", "非洲人", "非酋"];

/// 社群按鈕。Discord 沒有官方的分享網址，只複製圖片、不打開網站。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    X,
    Threads,
    Line,
    Facebook,
    Discord,
}

/// 組分享文字用的事實（全部來自程式已經算好的統計）。
#[derive(Deserialize, Serialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShareFacts {
    pub game: String,
    pub total: u32,
    pub top: u32,
    /// 平均幾抽出一個最高稀有度（0 表示沒有）
    pub avg: f64,
    /// 綜合評價名稱（空字串表示沒有評價）
    pub grade: String,
}

/// RFC 3986 的非保留字元以外全部編碼（空白是 %20，+ / = & ? # 都會編碼）。
const ENC: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

fn enc(s: &str) -> String {
    utf8_percent_encode(s, ENC).to_string()
}

fn fmt_int(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 最高稀有度的稱呼：字母等級（絕區零的 S）後面加「級」。
pub fn top_label(game: &str) -> String {
    let l = games::game_of(game).and_then(|g| g.tiers.iter().find(|t| t.tier == 3)).map(|t| t.label).unwrap_or("金");
    if l.chars().all(|c| c.is_ascii_alphabetic()) {
        format!("{l} 級")
    } else {
        l.to_string()
    }
}

/// 分享文字。遊戲代號必須在登記表裡、評價必須是固定的幾個名稱之一，否則拒絕。
pub fn compose_text(f: &ShareFacts) -> Result<String, String> {
    if !GAME_ORDER.contains(&f.game.as_str()) {
        return Err("不認得的遊戲".into());
    }
    let g = games::game_of(&f.game).ok_or("不認得的遊戲")?;
    if !f.grade.is_empty() && !GRADES.contains(&f.grade.as_str()) {
        return Err("不認得的評價".into());
    }
    if f.top > f.total {
        return Err("數字不對".into());
    }
    let mut s = format!("我在《{}》抽了 {} 抽，出了 {} 個 {}", g.name, fmt_int(f.total), fmt_int(f.top), top_label(&f.game));
    if f.avg.is_finite() && f.avg > 0.0 && f.avg < 100_000.0 {
        s.push_str(&format!("，平均 {:.1} 抽一個", f.avg));
    }
    if !f.grade.is_empty() {
        s.push_str(&format!("，運氣評價「{}」", f.grade));
    }
    s.push_str("。用「歐非手帳」記錄 #歐非手帳");
    Ok(s)
}

/// 各網站的發文頁網址；Discord 沒有網址（回傳 None）。
pub fn share_url(t: Target, text: &str) -> Option<String> {
    match t {
        // X 官方網頁意圖：text、url（https://docs.x.com/x-for-websites/post-button/guides/web-intent）
        Target::X => Some(format!("https://x.com/intent/tweet?text={}&url={}", enc(text), enc(PROJECT_URL))),
        // Threads 官方網頁意圖：text、url
        Target::Threads => Some(format!("https://www.threads.com/intent/post?text={}&url={}", enc(text), enc(PROJECT_URL))),
        // LINE「LINE it」分享：url、text（電腦上會在網頁選擇分享對象）
        Target::Line => Some(format!("https://social-plugins.line.me/lineit/share?url={}&text={}", enc(PROJECT_URL), enc(text))),
        // Facebook 的分享網址不能帶文字也不能帶圖；打開首頁，使用者在「在想些什麼？」貼上圖片
        Target::Facebook => Some("https://www.facebook.com/".into()),
        Target::Discord => None,
    }
}

/// 打開前最後檢查：https、白名單主機、沒有帳密與連接埠。
pub fn allowed_share_url(u: &str) -> bool {
    match url::Url::parse(u) {
        Ok(p) => p.scheme() == "https" && p.username().is_empty() && p.password().is_none() && p.port().is_none() && p.host_str().is_some_and(|h| SHARE_HOSTS.contains(&h)),
        Err(_) => false,
    }
}

const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// 檢查 PNG 並去掉所有中繼資料區塊（tEXt、iTXt、zTXt、eXIf、tIME、iCCP 等），只留畫面需要的區塊。
/// 回傳清理後的 PNG 與長寬。
pub fn clean_png(b: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    const KEEP: [&[u8; 4]; 8] = [b"IHDR", b"PLTE", b"tRNS", b"IDAT", b"IEND", b"sRGB", b"gAMA", b"pHYs"];
    let bad = || "圖片格式不對，請重新產生一次".to_string();
    if b.len() > MAX_PNG {
        return Err("圖片太大".into());
    }
    if b.len() < 8 + 25 || b[..8] != PNG_SIG {
        return Err(bad());
    }
    let mut out = Vec::with_capacity(b.len());
    out.extend_from_slice(&PNG_SIG);
    let mut i = 8;
    let (mut w, mut h) = (0u32, 0u32);
    let mut first = true;
    let mut ended = false;
    while i + 12 <= b.len() {
        let len = u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize;
        let ty: [u8; 4] = b[i + 4..i + 8].try_into().unwrap();
        let end = i.checked_add(12).and_then(|x| x.checked_add(len)).ok_or_else(bad)?;
        if end > b.len() {
            return Err(bad());
        }
        if first {
            if &ty != b"IHDR" || len != 13 {
                return Err(bad());
            }
            w = u32::from_be_bytes(b[i + 8..i + 12].try_into().unwrap());
            h = u32::from_be_bytes(b[i + 12..i + 16].try_into().unwrap());
            if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
                return Err("圖片尺寸不對".into());
            }
            first = false;
        }
        if KEEP.iter().any(|k| **k == ty) {
            out.extend_from_slice(&b[i..end]);
        }
        i = end;
        if &ty == b"IEND" {
            ended = true;
            break;
        }
    }
    if !ended {
        return Err(bad());
    }
    Ok((out, w, h))
}

/// 解開 PNG 成剪貼簿用的 DIB（BITMAPINFOHEADER＋由下往上的 32 位元 BGRA）。
pub fn png_to_dib(png_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(png_bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|_| "圖片解不開".to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("圖片太大")?];
    let info = reader.next_frame(&mut buf).map_err(|_| "圖片解不開".to_string())?;
    let (w, h) = (info.width as usize, info.height as usize);
    let ch = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Grayscale => 1,
        png::ColorType::Indexed => return Err("圖片格式不支援".into()),
    };
    let stride = info.line_size;
    let mut dib = Vec::with_capacity(40 + w * h * 4);
    let hdr = |v: &mut Vec<u8>, x: &[u8]| v.extend_from_slice(x);
    hdr(&mut dib, &40u32.to_le_bytes()); // biSize
    hdr(&mut dib, &(w as i32).to_le_bytes());
    hdr(&mut dib, &(h as i32).to_le_bytes()); // 正數：由下往上
    hdr(&mut dib, &1u16.to_le_bytes()); // biPlanes
    hdr(&mut dib, &32u16.to_le_bytes()); // biBitCount
    hdr(&mut dib, &0u32.to_le_bytes()); // BI_RGB
    hdr(&mut dib, &((w * h * 4) as u32).to_le_bytes());
    hdr(&mut dib, &2835i32.to_le_bytes()); // 72 DPI
    hdr(&mut dib, &2835i32.to_le_bytes());
    hdr(&mut dib, &0u32.to_le_bytes());
    hdr(&mut dib, &0u32.to_le_bytes());
    for y in (0..h).rev() {
        let row = &buf[y * stride..y * stride + w * ch];
        for x in 0..w {
            let p = &row[x * ch..x * ch + ch];
            let (r, g, b, a) = match ch {
                4 => (p[0], p[1], p[2], p[3]),
                3 => (p[0], p[1], p[2], 255),
                2 => (p[0], p[0], p[0], p[1]),
                _ => (p[0], p[0], p[0], 255),
            };
            // 卡片是不透明的；有透明時先疊在白底上，貼到不認得透明度的程式也不會變黑
            let mix = |c: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8;
            dib.extend_from_slice(&[mix(b), mix(g), mix(r), 255]);
        }
    }
    Ok(dib)
}

/// 放進系統剪貼簿：同時放 DIB（多數程式）與 PNG（瀏覽器、Discord 等），放完再確認一次。
#[cfg(windows)]
pub fn clipboard_set_png(hwnd: Option<isize>, png_bytes: &[u8]) -> Result<(), String> {
    use windows::core::w;
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_DIB: u32 = 8;
    let dib = png_to_dib(png_bytes)?;
    let busy = || "剪貼簿正被其他程式使用，稍後再試一次".to_string();
    unsafe {
        let fmt_png = RegisterClipboardFormatW(w!("PNG"));
        let owner = hwnd.map(|h| HWND(h as _));
        let mut opened = false;
        for _ in 0..12 {
            if OpenClipboard(owner).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        if !opened {
            return Err(busy());
        }
        let put = |fmt: u32, data: &[u8]| -> Result<(), String> {
            let hg = GlobalAlloc(GMEM_MOVEABLE, data.len()).map_err(|_| "記憶體不足".to_string())?;
            let p = GlobalLock(hg) as *mut u8;
            if p.is_null() {
                let _ = GlobalFree(Some(hg));
                return Err("記憶體不足".into());
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            let _ = GlobalUnlock(hg);
            if SetClipboardData(fmt, Some(HANDLE(hg.0))).is_err() {
                let _ = GlobalFree(Some(hg));
                return Err("圖片放不進剪貼簿".into());
            }
            Ok(())
        };
        let r = EmptyClipboard().map_err(|_| busy()).and_then(|_| put(CF_DIB, &dib)).and_then(|_| if fmt_png != 0 { put(fmt_png, png_bytes) } else { Ok(()) });
        let _ = CloseClipboard();
        r?;
        // 再確認一次：剪貼簿監控程式或遠端桌面有時會把內容換掉
        if IsClipboardFormatAvailable(CF_DIB).is_err() {
            return Err("圖片沒有留在剪貼簿裡，再試一次".into());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn clipboard_set_png(_hwnd: Option<isize>, _png: &[u8]) -> Result<(), String> {
    Err("這個系統還不支援複製圖片".into())
}

/// 檔案錯誤的白話說明（去掉「(os error N)」這類代號）。
pub fn io_text(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        NotFound => "找不到要存檔的資料夾".into(),
        PermissionDenied => "沒有權限寫入這個位置（或檔案正被其他程式開著）".into(),
        _ => regex::Regex::new(r"\s*\(os error \d+\)$").map(|r| r.replace(&e.to_string(), "").into_owned()).unwrap_or_else(|_| e.to_string()),
    }
}

/// 存檔的預設檔名：只有遊戲代號、版型與日期（不含帳號）。
pub fn file_name(game: &str, layout: &str, date: &str) -> Result<String, String> {
    if !GAME_ORDER.contains(&game) {
        return Err("不認得的遊戲".into());
    }
    let l = match layout {
        "portrait" => "直式",
        "landscape" => "橫式",
        _ => return Err("不認得的版型".into()),
    };
    if date.len() != 8 || !date.chars().all(|c| c.is_ascii_digit()) {
        return Err("日期不對".into());
    }
    Ok(format!("歐非手帳_{game}_{date}_{l}.png"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> ShareFacts {
        ShareFacts { game: "hsr".into(), total: 1234, top: 18, avg: 68.55, grade: "小歐".into() }
    }

    /// 用 png crate 做一張小圖，再手動插入中繼資料區塊。
    fn tiny_png(w: u32, h: u32) -> Vec<u8> {
        let mut v = Vec::new();
        {
            let mut e = png::Encoder::new(&mut v, w, h);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            e.add_text_chunk("Comment".into(), "C:\\Users\\someone\\secret uid 123456789".into()).unwrap();
            let mut wr = e.write_header().unwrap();
            let data: Vec<u8> = (0..w * h).flat_map(|i| [(i % 255) as u8, 10, 200, 255]).collect();
            wr.write_image_data(&data).unwrap();
        }
        v
    }

    fn chunk(ty: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut c = (data.len() as u32).to_be_bytes().to_vec();
        c.extend_from_slice(ty);
        c.extend_from_slice(data);
        c.extend_from_slice(&[0, 0, 0, 0]);
        c
    }

    fn types(b: &[u8]) -> Vec<String> {
        let mut out = vec![];
        let mut i = 8;
        while i + 12 <= b.len() {
            let len = u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize;
            out.push(String::from_utf8_lossy(&b[i + 4..i + 8]).into_owned());
            i += 12 + len;
        }
        out
    }

    #[test]
    fn text_has_only_game_numbers_and_grade() {
        let t = compose_text(&facts()).unwrap();
        assert_eq!(t, "我在《崩壞：星穹鐵道》抽了 1,234 抽，出了 18 個 5★，平均 68.5 抽一個，運氣評價「小歐」。用「歐非手帳」記錄 #歐非手帳");
        // 沒有評價、沒有平均時不留空洞
        let t = compose_text(&ShareFacts { game: "nte".into(), total: 40, top: 0, avg: 0.0, grade: "".into() }).unwrap();
        assert_eq!(t, "我在《異環》抽了 40 抽，出了 0 個 5★。用「歐非手帳」記錄 #歐非手帳");
        // 絕區零的 S 加「級」
        assert!(compose_text(&ShareFacts { game: "zzz".into(), ..facts() }).unwrap().contains("18 個 S 級"));
    }

    #[test]
    fn text_rejects_free_form_values() {
        assert!(compose_text(&ShareFacts { game: "".into(), ..facts() }).is_err(), "空遊戲代號不能被當成終末地");
        assert!(compose_text(&ShareFacts { game: "hsr&uid=1".into(), ..facts() }).is_err());
        assert!(compose_text(&ShareFacts { grade: "uid 800000001".into(), ..facts() }).is_err());
        assert!(compose_text(&ShareFacts { top: 9, total: 3, ..facts() }).is_err());
        assert!(!compose_text(&ShareFacts { avg: f64::NAN, ..facts() }).unwrap().contains("平均"));
    }

    #[test]
    fn urls_are_encoded_and_whitelisted() {
        let t = compose_text(&facts()).unwrap();
        for target in [Target::X, Target::Threads, Target::Line, Target::Facebook] {
            let u = share_url(target, &t).unwrap();
            assert!(allowed_share_url(&u), "{u}");
            let p = url::Url::parse(&u).unwrap();
            // 解回來只有固定的參數，值與原文一致
            for (k, v) in p.query_pairs() {
                match k.as_ref() {
                    "text" => assert_eq!(v, t),
                    "url" => assert_eq!(v, PROJECT_URL),
                    other => panic!("多了參數 {other}"),
                }
            }
        }
        let x = share_url(Target::X, "a b+c&d=e#f/g").unwrap();
        assert_eq!(x, "https://x.com/intent/tweet?text=a%20b%2Bc%26d%3De%23f%2Fg&url=https%3A%2F%2Fgithub.com%2Fynyrworks%2Fluck-ledger");
        assert_eq!(share_url(Target::Discord, &t), None);
        assert!(share_url(Target::Facebook, &t).unwrap().find('?').is_none(), "Facebook 不帶任何參數");
    }

    #[test]
    fn whitelist_rejects_other_hosts() {
        for u in [
            "http://x.com/intent/tweet",
            "https://x.com.evil.example/intent/tweet",
            "https://evil.example/?u=https://x.com",
            "https://user:pw@x.com/",
            "https://x.com:8443/",
            "https://twitter.com/intent/tweet",
            "javascript:alert(1)",
            "file:///C:/Windows",
            "",
        ] {
            assert!(!allowed_share_url(u), "{u}");
        }
    }

    #[test]
    fn png_metadata_is_removed() {
        let raw = tiny_png(3, 2);
        assert!(types(&raw).contains(&"tEXt".to_string()));
        // 再插入 eXIf、tIME、iTXt（IHDR 之後）
        let ihdr_end = 8 + 12 + 13;
        let mut b = raw[..ihdr_end].to_vec();
        b.extend(chunk(b"eXIf", b"MM\0*uid"));
        b.extend(chunk(b"tIME", &[7, 234, 1, 1, 0, 0, 0]));
        b.extend(chunk(b"iTXt", b"Author\0\0\0\0\0someone"));
        b.extend_from_slice(&raw[ihdr_end..]);
        b.extend_from_slice(b"trailing garbage after IEND");
        let (clean, w, h) = clean_png(&b).unwrap();
        assert_eq!((w, h), (3, 2));
        assert_eq!(types(&clean), ["IHDR", "IDAT", "IEND"]);
        let s = String::from_utf8_lossy(&clean);
        assert!(!s.contains("secret") && !s.contains("someone") && !s.contains("Users") && !s.contains("trailing"));
        // 清理後仍是合法 PNG，也能轉成剪貼簿格式
        let dib = png_to_dib(&clean).unwrap();
        assert_eq!(dib.len(), 40 + 3 * 2 * 4);
        // 由下往上：第一列像素是原圖最後一列的第一點（i=3 → r=3）
        assert_eq!(&dib[40..44], &[200, 10, 3, 255]);
    }

    #[test]
    fn png_rejects_bad_input() {
        assert!(clean_png(b"").is_err());
        assert!(clean_png(b"GIF89a.................................").is_err());
        let raw = tiny_png(2, 2);
        assert!(clean_png(&raw[..raw.len() - 12]).is_err(), "沒有 IEND");
        let mut big = raw.clone();
        big[16..20].copy_from_slice(&5000u32.to_be_bytes());
        assert!(clean_png(&big).is_err(), "太寬");
        let mut lie = raw.clone();
        lie[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(clean_png(&lie).is_err(), "區塊長度超出檔案");
    }

    /// 真的剪貼簿驗證一次：先把原本的內容存在記憶體（不輸出、不記錄），放圖片、確認，再還原原本內容。
    /// 平常不跑：`cargo test real_clipboard -- --ignored`
    #[cfg(windows)]
    #[test]
    #[ignore = "會用到真的剪貼簿，只在手動驗證時跑一次"]
    fn real_clipboard_roundtrip() {
        use windows::core::w;
        use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
        use windows::Win32::System::DataExchange::*;
        use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
        // GDI 物件類的格式無法用記憶體區塊保存；其中 CF_BITMAP 等會由 DIB 自動合成，不用保存
        const GDI: [u32; 8] = [2, 3, 9, 14, 0x80, 0x82, 0x83, 0x8e];
        let open = || {
            for _ in 0..20 {
                if unsafe { OpenClipboard(None) }.is_ok() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            panic!("剪貼簿打不開");
        };
        let read = |fmt: u32| -> Option<Vec<u8>> {
            unsafe {
                let h = GetClipboardData(fmt).ok()?;
                let hg = HGLOBAL(h.0);
                let n = GlobalSize(hg);
                let p = GlobalLock(hg) as *const u8;
                if p.is_null() {
                    return None;
                }
                let v = std::slice::from_raw_parts(p, n).to_vec();
                let _ = GlobalUnlock(hg);
                Some(v)
            }
        };
        // 1. 保存
        open();
        let mut saved: Vec<(u32, Vec<u8>)> = vec![];
        let mut fmt = 0u32;
        let mut has_dib = false;
        let mut gdi_only = false;
        loop {
            fmt = unsafe { EnumClipboardFormats(fmt) };
            if fmt == 0 {
                break;
            }
            if fmt == 8 || fmt == 17 {
                has_dib = true;
            }
            if GDI.contains(&fmt) {
                gdi_only |= fmt == 2 || fmt == 14 || fmt == 3;
                continue;
            }
            if let Some(v) = read(fmt) {
                saved.push((fmt, v));
            }
        }
        unsafe { CloseClipboard().unwrap() };
        assert!(!gdi_only || has_dib, "剪貼簿裡有無法保存的圖形格式，為了不弄丟內容，這次不測");
        // 2. 放圖片並確認
        let png = tiny_png(4, 3);
        let (clean, _, _) = clean_png(&png).unwrap();
        let result = clipboard_set_png(None, &clean);
        let mut check = Ok(());
        if result.is_ok() {
            open();
            let fmt_png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
            let dib = read(8);
            let got = read(fmt_png);
            unsafe { CloseClipboard().unwrap() };
            if dib.map(|d| d.len()) != Some(40 + 4 * 3 * 4) {
                check = Err("DIB 不對");
            } else if got.as_deref().and_then(|g| g.get(..clean.len())) != Some(&clean[..]) {
                check = Err("PNG 不對");
            }
        }
        // 3. 還原原本內容（不論成功與否）
        open();
        unsafe {
            EmptyClipboard().unwrap();
            for (f, v) in &saved {
                let hg = GlobalAlloc(GMEM_MOVEABLE, v.len().max(1)).unwrap();
                let p = GlobalLock(hg) as *mut u8;
                std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
                let _ = GlobalUnlock(hg);
                if SetClipboardData(*f, Some(HANDLE(hg.0))).is_err() {
                    let _ = GlobalFree(Some(hg));
                }
            }
            CloseClipboard().unwrap();
        }
        result.unwrap();
        check.unwrap();
    }

    #[test]
    fn io_errors_are_plain() {
        assert_eq!(io_text(&std::io::Error::from(std::io::ErrorKind::NotFound)), "找不到要存檔的資料夾");
        assert!(!io_text(&std::io::Error::from_raw_os_error(112)).contains("os error"));
    }

    #[test]
    fn file_name_has_no_account() {
        assert_eq!(file_name("hsr", "portrait", "20270101").unwrap(), "歐非手帳_hsr_20270101_直式.png");
        assert_eq!(file_name("arknights_yostar", "landscape", "20270101").unwrap(), "歐非手帳_arknights_yostar_20270101_橫式.png");
        assert!(file_name("..\\..\\x", "portrait", "20270101").is_err());
        assert!(file_name("hsr", "square", "20270101").is_err());
        assert!(file_name("hsr", "portrait", "2027/1/1").is_err());
    }
}
