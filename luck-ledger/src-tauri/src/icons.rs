//! 物品頭像快取：預設在背景自動把有紀錄的遊戲的整份公開圖鑑下載到 %LOCALAPPDATA%\LuckLedger\icons\<遊戲>\，
//! 之後完全離線讀取。請求不帶 UID、token、Cookie 或任何個人資料。圖片版權屬各遊戲公司，只存在本機。
//!
//! 隱私：不論紀錄裡有哪些角色，抓的一律是「整份圖鑑裡本機還沒有的全部項目」；
//! 紀錄只在本機用來判斷「是不是該檢查圖鑑了」，絕不會只抓使用者擁有的角色（那會洩漏持有內容）。
//!
//! 來源（只讀公開 JSON 與圖片，不使用其程式碼；與 Go 版相同）：
//!   - 終末地：bhaoo/ArkMetaData
//!   - 星穹鐵道：Mar-7th/StarRailRes（AGPL-3.0 資料庫；僅下載圖片與索引）
//!   - 絕區零：EnkaNetwork/API-docs store/zzz 與 enka.network/ui/zzz；邦布取自 Gaiiiaaa-GH/ZZZdle-Assets
//!   - 白銀之城：官網角色介紹頁頭像（2026-12-22 核對的網址快照）

use crate::games::{GAME_ARKNIGHTS, GAME_ENDFIELD, GAME_GENSHIN, GAME_HSR, GAME_SILVER, GAME_WUWA, GAME_ZZZ};
use crate::jobs::Reporter;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

const ARK_META: &str = "https://raw.githubusercontent.com/bhaoo/ArkMetaData/refs/heads/main/";
const STAR_RAIL: &str = "https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/";
const ENKA_STORE: &str = "https://raw.githubusercontent.com/EnkaNetwork/API-docs/master/store/zzz/";
const ENKA_UI: &str = "https://enka.network";
const ZZZDLE: &str = "https://raw.githubusercontent.com/Gaiiiaaa-GH/ZZZdle-Assets/master/bangboo/";
const SILVER_NUXT: &str = "https://silverpalace.elementagames.com/_nuxt/";
const ENKA_GI: &str = "https://raw.githubusercontent.com/EnkaNetwork/API-docs/master/store/gi/";
const ENCORE: &str = "https://api.encore.moe/";
const AK_TW: &str = "https://raw.githubusercontent.com/ArknightsAssets/ArknightsGamedata/master/tw/gamedata/excel/";
const AK_AVATAR: &str = "https://raw.githubusercontent.com/yuanyan3060/ArknightsGameResource/main/avatar/";

/// 允許下載的主機（同時列在 THIRD_PARTY.md）。
pub const ALLOWED_HOSTS: [&str; 5] = ["raw.githubusercontent.com", "enka.network", "silverpalace.elementagames.com", "api.encore.moe", "api-v2.encore.moe"];

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct IconEntry {
    pub id: String,
    pub names: Vec<String>,
    pub rarity: i64,
    pub kind: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
}

pub struct Source {
    pub game: &'static str,
    pub name: &'static str,
    pub home: &'static str,
    pub note: &'static str,
    pub gap: Duration,
    /// 圖鑑多久重新檢查一次（資料表很大的來源拉長，避免每天重抓）
    pub refresh_days: i64,
}

pub fn source(game: &str) -> Option<Source> {
    Some(match game {
        GAME_ENDFIELD => Source { game: GAME_ENDFIELD, name: "bhaoo/ArkMetaData", home: "https://github.com/bhaoo/ArkMetaData", note: "", gap: Duration::ZERO, refresh_days: 1 },
        GAME_HSR => Source { game: GAME_HSR, name: "Mar-7th/StarRailRes", home: "https://github.com/Mar-7th/StarRailRes", note: "AGPL-3.0 資料庫，只下載圖片與索引", gap: Duration::ZERO, refresh_days: 1 },
        GAME_ZZZ => Source { game: GAME_ZZZ, name: "EnkaNetwork API-docs（store/zzz）", home: "https://github.com/EnkaNetwork/API-docs", note: "邦布取自 Gaiiiaaa-GH/ZZZdle-Assets，以物品 ID 對應", gap: Duration::ZERO, refresh_days: 1 },
        GAME_SILVER => Source { game: GAME_SILVER, name: "白銀之城官網角色介紹", home: "https://silverpalace.elementagames.com/zh-tw/roles", note: "只有官網列出的角色，不含偵探與獨白；官網改版後網址可能失效", gap: Duration::from_millis(600), refresh_days: 1 },
        GAME_GENSHIN => Source { game: GAME_GENSHIN, name: "EnkaNetwork API-docs（store/gi）", home: "https://github.com/EnkaNetwork/API-docs", note: "角色與 4★ 以上武器；圖片在 enka.network", gap: Duration::ZERO, refresh_days: 1 },
        GAME_WUWA => Source { game: GAME_WUWA, name: "Encore（api.encore.moe）", home: "https://encore.moe", note: "繁中角色與武器圖鑑；逐張慢慢下載", gap: Duration::from_millis(300), refresh_days: 1 },
        GAME_ARKNIGHTS => Source {
            game: GAME_ARKNIGHTS,
            name: "ArknightsAssets/ArknightsGamedata（台服資料表）＋ yuanyan3060/ArknightsGameResource（頭像）",
            home: "https://github.com/ArknightsAssets/ArknightsGamedata",
            note: "繁中名取自台服資料表（約 20 MB，一週檢查一次）；台服還沒有的幹員保留國服名稱、沒有頭像",
            gap: Duration::ZERO,
            refresh_days: 7,
        },
        _ => return None,
    })
}

/// 官網角色介紹頁的頭像、繁中名與英文名（偵探兩個造型同名，無法對應抽卡紀錄，不列入）。
/// 中英文以官網同一份角色設定的索引配對（頁面本身就是這樣取名稱，2026-12-22 核對）；
/// 絆生在官網還沒有英文與繁中文字，英文名取自 Silver Palace Lab（非官方）。
pub const SILVER_ROLES: [(&str, &str, &str, &str); 20] = [
    ("2", "char_avatar_2.dLIV1OzQ.png", "阿芙·女僕", "Alf (Maid)"),
    ("3", "char_avatar_3.BuJVHaW_.png", "爾閣・酒保", "Argos (Bartender)"),
    ("4", "char_avatar_4.DmxszYUP.png", "『灰姑娘』", "Cinderella"),
    ("5", "char_avatar_5.b4q62fU7.png", "馨西亞二世·千金", "Cynthia II (Luna's Scion)"),
    ("6", "char_avatar_6.D1huW33M.png", "法索·醫生", "Firtho (Doctor)"),
    ("7", "char_avatar_7.1UWBWFae.png", "勞倫·警長", "Lorin (Chief Inspector)"),
    ("8", "char_avatar_8.DxzG8jvh.png", "紅薔薇・舞者", "Red Rose (Dancer)"),
    ("9", "char_avatar_9.B4t25PrS.png", "庫拉蒂・騎士", "Gratia (Knight)"),
    ("10", "char_avatar_10.CildvPpc.png", "雷可司・督察", "Rex (Superintendent)"),
    ("11", "char_avatar_11.mUa5Ow0l.png", "邊沁・祕書", "Bentham (Secretary)"),
    ("12", "char_avatar_12.998u-Cgy.png", "格林・記者", "Grimm (Journalist)"),
    ("13", "char_avatar_13.Duk6F9wW.png", "咯噔隊長・維修工", "Captain Kaboom (Technician)"),
    ("14", "char_avatar_14.uFJLrMud.png", "古科・學徒", "Gucia (Apprentice)"),
    ("15", "char_avatar_15.C7pZ7kgh.png", "摩戈・守墓人", "Morgane (Gravekeeper)"),
    ("16", "char_avatar_16.CK5RYbwG.png", "考狄萊・壞學生", "Cordelia (Delinquent)"),
    ("17", "char_avatar_17.w985Utsj.png", "梭閃・信使", "Susan (Messenger)"),
    ("18", "char_avatar_18.Bz6k2jM8.png", "菲斯・招待", "Feys (Host)"),
    ("19", "char_avatar_19.Cmtx-1_u.png", "藍舌・軍師", "Skink (Strategist)"),
    ("20", "char_avatar_20.Cx3UGiaN.png", "汀思黎・優等生", "Tinsley (Star Student)"),
    ("21", "char_avatar_21.BShCw0tw.png", "絆生・清道夫", "Bunsen"),
];

pub fn safe_name(s: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[A-Za-z0-9_.-]{1,80}$").unwrap()).is_match(s)
}

/// 名稱比對寫法：完整名稱、去掉『』「」《》、「・」前的角色名，以及英文名括號前的部分
/// （官方英文紀錄只寫 Gratia，官網是 Gratia (Knight)）。
pub fn silver_name_variants(full: &str) -> Vec<String> {
    let mut out = vec![full.to_string()];
    let mut add = |v: &str| {
        let v = v.trim();
        if !v.is_empty() && !out.iter().any(|x| x == v) {
            out.push(v.to_string());
        }
    };
    let bare: String = full.chars().filter(|c| !"『』「」《》".contains(*c)).collect();
    add(&bare);
    if let Some(i) = bare.find(['・', '·', '‧', '(', '（']).filter(|i| *i > 0) {
        add(&bare[..i]);
    }
    out
}

type Get<'a> = &'a (dyn Fn(&str) -> Result<Vec<u8>, String> + Sync);

fn json(get: Get, url: &str, what: &str) -> Result<Value, String> {
    serde_json::from_slice(&get(url)?).map_err(|e| format!("{what}格式不符：{e}"))
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn fetch_endfield(get: Get) -> Result<Vec<IconEntry>, String> {
    let mut out = vec![];
    for (file, kind) in [("characters", "char"), ("weapons", "weapon")] {
        let v = json(get, &format!("{ARK_META}endfield/data/{file}.json"), "終末地圖鑑")?;
        for r in v.as_array().ok_or("終末地圖鑑格式不符")? {
            let (id, icon, rarity) = (s(&r["id"]), s(&r["assets"]["icon"]), r["rarity"].as_i64().unwrap_or(0));
            if id.is_empty() || icon.is_empty() || rarity < 4 {
                continue;
            }
            let names = ["zh-tw", "zh-cn", "en-us", "ja-jp"].iter().map(|l| s(&r["name"][*l])).filter(|n| !n.is_empty()).collect();
            out.push(IconEntry { id, names, rarity, kind: kind.into(), url: format!("{ARK_META}{icon}"), file: String::new() });
        }
    }
    Ok(out)
}

fn fetch_hsr(get: Get) -> Result<Vec<IconEntry>, String> {
    let mut names: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut out = vec![];
    for lang in ["cht", "en"] {
        for (file, kind) in [("characters", "char"), ("light_cones", "weapon")] {
            let v = json(get, &format!("{STAR_RAIL}index_new/{lang}/{file}.json"), "星鐵圖鑑")?;
            for (id, r) in v.as_object().ok_or("星鐵圖鑑格式不符")? {
                let rid = if s(&r["id"]).is_empty() { id.clone() } else { s(&r["id"]) };
                let name = s(&r["name"]);
                if !name.is_empty() {
                    names.entry(rid.clone()).or_default().push(name);
                }
                let (icon, rarity) = (s(&r["icon"]), r["rarity"].as_i64().unwrap_or(0));
                if lang != "cht" || icon.is_empty() || rarity < 4 {
                    continue;
                }
                out.push(IconEntry { id: rid, rarity, kind: kind.into(), url: format!("{STAR_RAIL}{icon}"), ..Default::default() });
            }
        }
    }
    for e in out.iter_mut() {
        e.names = names.get(&e.id).cloned().unwrap_or_default();
    }
    Ok(out)
}

fn fetch_bangboo(get: Get) -> Result<Vec<IconEntry>, String> {
    let v = json(get, &format!("{ZZZDLE}bangboo_raw.json"), "邦布清單")?;
    let mut out = vec![];
    for r in v.as_array().ok_or("邦布清單格式不符")? {
        let (slug, href) = (s(&r["slug"]), s(&r["page_href"]));
        let id = href.strip_prefix("/bangboo/").unwrap_or(&href).to_string();
        if !r["has_asset"].as_bool().unwrap_or(false) || slug.is_empty() || id.is_empty() || id.contains(['/', '?', '#']) || !safe_name(&slug) {
            continue;
        }
        out.push(IconEntry { id, kind: "bangboo".into(), url: format!("{ZZZDLE}icons/{slug}.webp"), names: vec![s(&r["name"])], ..Default::default() });
    }
    Ok(out)
}

fn fetch_zzz(get: Get) -> Result<Vec<IconEntry>, String> {
    let locs = json(get, &format!("{ENKA_STORE}locs.json"), "絕區零文字表")?;
    let loc = |key: &str| -> Vec<String> { ["zh-tw", "zh-cn", "en"].iter().map(|l| s(&locs[*l][key])).filter(|n| !n.is_empty()).collect() };
    let mut out = vec![];
    let av = json(get, &format!("{ENKA_STORE}avatars.json"), "絕區零代理人表")?;
    for (id, a) in av.as_object().ok_or("絕區零代理人表格式不符")? {
        let img = if s(&a["CircleIcon"]).is_empty() { s(&a["Image"]) } else { s(&a["CircleIcon"]) };
        if img.is_empty() {
            continue;
        }
        // Enka 的 Rarity：4 = S、3 = A，與抽卡紀錄 rank_type 相同
        out.push(IconEntry { id: id.clone(), rarity: a["Rarity"].as_i64().unwrap_or(0), kind: "char".into(), url: format!("{ENKA_UI}{img}"), names: loc(&s(&a["Name"])), file: String::new() });
    }
    let wp = json(get, &format!("{ENKA_STORE}weapons.json"), "絕區零音擎表")?;
    for (id, w) in wp.as_object().ok_or("絕區零音擎表格式不符")? {
        let (img, rarity) = (s(&w["ImagePath"]), w["Rarity"].as_i64().unwrap_or(0));
        if img.is_empty() || rarity < 3 {
            continue;
        }
        out.push(IconEntry { id: id.clone(), rarity, kind: "weapon".into(), url: format!("{ENKA_UI}{img}"), names: loc(&s(&w["ItemName"])), file: String::new() });
    }
    // 邦布另一來源；失敗不影響代理人與音擎。
    if let Ok(bb) = fetch_bangboo(get) {
        out.extend(bb);
    }
    Ok(out)
}

fn fetch_silver() -> Vec<IconEntry> {
    SILVER_ROLES
        .iter()
        .map(|(no, file, zh, en)| {
            let mut names = silver_name_variants(zh);
            names.extend(silver_name_variants(en).into_iter().filter(|n| !names.contains(n)).collect::<Vec<_>>());
            IconEntry { id: format!("role{no}"), kind: "char".into(), url: format!("{SILVER_NUXT}{file}"), names, ..Default::default() }
        })
        .collect()
}

fn fetch_genshin(get: Get) -> Result<Vec<IconEntry>, String> {
    let locs = json(get, &format!("{ENKA_GI}locs.json"), "原神文字表")?;
    let loc = |hash: &Value| -> Vec<String> {
        let k = match hash {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            _ => return vec![],
        };
        let mut v: Vec<String> = ["zh-tw", "zh-cn", "en"].iter().map(|l| s(&locs[*l][&k])).filter(|n| !n.is_empty()).collect();
        v.dedup();
        v
    };
    let mut out = vec![];
    let av = json(get, &format!("{ENKA_GI}avatars.json"), "原神角色表")?;
    for (id, a) in av.as_object().ok_or("原神角色表格式不符")? {
        // 主角與造型（id 帶 -）不在祈願裡
        if id.contains('-') || id == "10000005" || id == "10000007" {
            continue;
        }
        let side = s(&a["SideIconName"]);
        let rarity = match s(&a["QualityType"]).as_str() {
            "QUALITY_ORANGE" | "QUALITY_ORANGE_SP" => 5,
            "QUALITY_PURPLE" => 4,
            _ => 0,
        };
        if side.is_empty() || rarity == 0 {
            continue;
        }
        // 側面小圖 UI_AvatarIcon_Side_X → 正面頭像 UI_AvatarIcon_X
        let icon = side.replace("UI_AvatarIcon_Side_", "UI_AvatarIcon_");
        out.push(IconEntry { id: id.clone(), rarity, kind: "char".into(), url: format!("{ENKA_UI}{icon}"), names: loc(&a["NameTextMapHash"]), file: String::new() });
    }
    let wp = json(get, &format!("{ENKA_GI}weapons.json"), "原神武器表")?;
    for (id, w) in wp.as_object().ok_or("原神武器表格式不符")? {
        let (icon, rarity) = (s(&w["Icon"]), w["Rarity"].as_i64().unwrap_or(0));
        if icon.is_empty() || rarity < 4 {
            continue;
        }
        out.push(IconEntry { id: id.clone(), rarity, kind: "weapon".into(), url: format!("{ENKA_UI}{icon}"), names: loc(&w["NameTextMapHash"]), file: String::new() });
    }
    Ok(out)
}

fn fetch_wuwa(get: Get) -> Result<Vec<IconEntry>, String> {
    let mut names: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut out = vec![];
    for lang in ["zh-Hant", "zh-Hans"] {
        let ch = json(get, &format!("{ENCORE}{lang}/character"), "鳴潮角色表")?;
        for r in ch["roleList"].as_array().ok_or("鳴潮角色表格式不符")? {
            let id = r["Id"].as_i64().map(|n| n.to_string()).unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            names.entry(id.clone()).or_default().push(s(&r["Name"]));
            if lang == "zh-Hant" {
                out.push(IconEntry { id, rarity: r["QualityId"].as_i64().unwrap_or(0), kind: "char".into(), url: s(&r["RoleHeadIcon"]), ..Default::default() });
            }
        }
        let wp = json(get, &format!("{ENCORE}{lang}/weapon"), "鳴潮武器表")?;
        for r in wp["weapons"].as_array().ok_or("鳴潮武器表格式不符")? {
            let (id, rarity) = (r["Id"].as_i64().map(|n| n.to_string()).unwrap_or_default(), r["QualityId"].as_i64().unwrap_or(0));
            if id.is_empty() || rarity < 4 {
                continue;
            }
            names.entry(id.clone()).or_default().push(s(&r["Name"]));
            if lang == "zh-Hant" {
                out.push(IconEntry { id, rarity, kind: "weapon".into(), url: s(&r["Icon"]), ..Default::default() });
            }
        }
    }
    // 圖片網址來自對方回應：只收白名單主機上的 https 網址
    out.retain(|e| url::Url::parse(&e.url).ok().filter(|u| u.scheme() == "https").and_then(|u| u.host_str().map(|h| ALLOWED_HOSTS.contains(&h))).unwrap_or(false));
    for e in out.iter_mut() {
        let mut v = names.get(&e.id).cloned().unwrap_or_default();
        v.retain(|n| !n.is_empty());
        v.dedup();
        e.names = v;
    }
    Ok(out)
}

fn fetch_arknights(get: Get) -> Result<Vec<IconEntry>, String> {
    let t = json(get, &format!("{AK_TW}character_table.json"), "明日方舟角色表")?;
    let mut out = vec![];
    for (id, c) in t.as_object().ok_or("明日方舟角色表格式不符")? {
        if !id.starts_with("char_") || !safe_name(id) || c["isNotObtainable"].as_bool().unwrap_or(false) || matches!(s(&c["profession"]).as_str(), "TOKEN" | "TRAP") {
            continue;
        }
        let rarity: i64 = s(&c["rarity"]).strip_prefix("TIER_").and_then(|n| n.parse().ok()).unwrap_or(0);
        // 尋訪會出 3★～6★；3★ 也收，日、英、韓服的紀錄才能用角色 ID 對到繁中名
        if rarity < 3 {
            continue;
        }
        let names = [s(&c["name"]), s(&c["appellation"])].into_iter().filter(|n| !n.is_empty()).collect();
        out.push(IconEntry { id: id.clone(), rarity, kind: "char".into(), url: format!("{AK_AVATAR}{id}.png"), names, file: String::new() });
    }
    Ok(out)
}

pub fn fetch_catalog(game: &str, get: Get) -> Result<Vec<IconEntry>, String> {
    match game {
        GAME_GENSHIN => fetch_genshin(get),
        GAME_WUWA => fetch_wuwa(get),
        GAME_ARKNIGHTS => fetch_arknights(get),
        GAME_ENDFIELD => fetch_endfield(get),
        GAME_HSR => fetch_hsr(get),
        GAME_ZZZ => fetch_zzz(get),
        GAME_SILVER => Ok(fetch_silver()),
        _ => Err("此遊戲沒有圖片來源".into()),
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct IconIndex {
    pub game: String,
    pub source: String,
    pub home: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub updated_at: String,
    pub entries: Vec<IconEntry>,
    pub failed: i64,
}

pub fn looks_like_image(b: &[u8]) -> Option<&'static str> {
    if b.len() < 12 {
        return None;
    }
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(b"\xFF\xD8\xFF") {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

pub fn file_name(e: &IconEntry) -> String {
    let path = e.url.split('?').next().unwrap_or("");
    let ext = Path::new(path).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    let ext = if ["png", "webp", "jpg", "gif"].contains(&ext.as_str()) { ext } else { "png".into() };
    let name = format!("{}_{}.{}", e.kind, e.id, ext);
    if safe_name(&name) {
        name
    } else {
        String::new()
    }
}

/// 這個項目在本機的圖片檔名（檔案確實存在才算）。索引沒記檔名時用固定規則推出來，
/// 所以下載到一半、索引還沒寫回時，已抓到的圖片也能馬上顯示。
fn entry_file(dir: &Path, e: &IconEntry) -> Option<String> {
    let name = if e.file.is_empty() { file_name(e) } else { e.file.clone() };
    (safe_name(&name) && std::fs::metadata(dir.join(&name)).map(|m| m.is_file() && m.len() > 0).unwrap_or(false)).then_some(name)
}

fn write_atomic(p: &Path, b: &[u8]) -> std::io::Result<()> {
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, b)?;
    std::fs::rename(&tmp, p)
}

pub struct IconCache {
    pub dir: PathBuf,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct IconStatus {
    pub game: String,
    pub available: bool,
    pub source: String,
    pub home: String,
    pub note: String,
    pub cached: i64,
    pub failed: i64,
    /// 圖鑑裡的物品總數（還沒下載過索引時為 0）
    pub total: i64,
    pub updated_at: String,
    pub by_id: BTreeMap<String, String>,
    pub by_name: BTreeMap<String, String>,
    /// 物品 ID → 圖鑑名稱（紀錄本身沒有名稱時用來顯示）
    pub names: BTreeMap<String, String>,
}

/// 可匯入的既有圖片快取（例如舊版程式的 cache\icons）。
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct IconSource {
    pub path: String,
    /// 各遊戲的圖片張數
    pub games: BTreeMap<String, i64>,
    pub total: i64,
}

/// 檢查資料夾是不是圖片快取：底下要有 <遊戲>\index.json。也接受選到上一層（含 icons 子資料夾）。
pub fn describe_source(p: &Path) -> Option<IconSource> {
    let root = if p.join("icons").is_dir() && !crate::games::GAME_ORDER.iter().any(|g| p.join(g).join("index.json").is_file()) { p.join("icons") } else { p.to_path_buf() };
    let mut out = IconSource { path: root.to_string_lossy().into_owned(), ..Default::default() };
    for g in crate::games::GAME_ORDER {
        let Ok(b) = std::fs::read(root.join(g).join("index.json")) else { continue };
        let Ok(idx) = serde_json::from_slice::<IconIndex>(&b) else { continue };
        let n = idx.entries.iter().filter(|e| entry_file(&root.join(g), e).is_some()).count() as i64;
        if n > 0 {
            out.games.insert(g.to_string(), n);
            out.total += n;
        }
    }
    (out.total > 0).then_some(out)
}

/// 單一遊戲的下載結果（一次抓多款時逐款回報，其中一款失敗不影響其他款）。
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct GameResult {
    pub game: String,
    pub cached: i64,
    pub failed: i64,
    pub total: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
}

/// 進度訊息前面加上遊戲名稱與第幾款。
struct Prefixed<'a> {
    inner: &'a dyn Reporter,
    prefix: String,
}

impl Reporter for Prefixed<'_> {
    fn stage(&self, s: &str) {
        self.inner.stage(&format!("{}{}", self.prefix, s));
    }
    fn progress(&self, done: i64, total: i64) {
        self.inner.progress(done, total);
    }
    fn warn(&self, s: &str) {
        self.inner.warn(s);
    }
    fn added(&self, n: i64) {
        self.inner.added(n);
    }
    fn cancelled(&self) -> bool {
        self.inner.cancelled()
    }
}

impl IconCache {
    pub fn game_dir(&self, game: &str) -> Option<PathBuf> {
        source(game).map(|_| self.dir.join(game))
    }

    pub fn load_index(&self, game: &str) -> Option<IconIndex> {
        let b = std::fs::read(self.game_dir(game)?.join("index.json")).ok()?;
        serde_json::from_slice(&b).ok()
    }

    pub fn status(&self, game: &str) -> IconStatus {
        let mut out = IconStatus { game: game.into(), ..Default::default() };
        let Some(src) = source(game) else {
            out.note = "目前找不到這款遊戲的單一物品頭像公開來源，以替代圖顯示。".into();
            return out;
        };
        out.available = true;
        out.source = src.name.into();
        out.home = src.home.into();
        out.note = src.note.into();
        let Some(idx) = self.load_index(game) else { return out };
        out.total = idx.entries.len() as i64;
        let dir = self.dir.join(game);
        for e in &idx.entries {
            if let Some(n) = e.names.iter().find(|n| !n.is_empty()) {
                out.names.insert(e.id.clone(), n.clone());
            }
            let Some(file) = entry_file(&dir, e) else { continue };
            out.cached += 1;
            out.by_id.insert(e.id.clone(), file.clone());
            for n in &e.names {
                out.by_name.insert(n.clone(), file.clone());
            }
        }
        out.failed = idx.failed.min(out.total - out.cached);
        out.updated_at = idx.updated_at;
        out
    }

    /// 讀取快取圖片（只允許安全檔名）；回傳 (內容, MIME)。
    pub fn read(&self, game: &str, file: &str) -> Option<(Vec<u8>, &'static str)> {
        if !safe_name(file) || file == "index.json" {
            return None;
        }
        let b = std::fs::read(self.game_dir(game)?.join(file)).ok()?;
        let mime = looks_like_image(&b)?;
        Some((b, mime))
    }

    /// 下載整份圖鑑；已存在的檔案不重抓。可取消，取消時仍寫入已完成部分的索引。
    pub fn download(&self, game: &str, get: Get, rep: &dyn Reporter, gap_sleep: &(dyn Fn(Duration) -> bool + Sync)) -> Result<IconStatus, String> {
        let src = source(game).ok_or("此遊戲沒有圖片來源")?;
        let dir = self.dir.join(game);
        rep.stage("讀取圖鑑索引…");
        let mut entries = fetch_catalog(game, get)?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("建立快取資料夾失敗：{e}"))?;
        let total = entries.len() as i64;
        // 先把圖鑑（名稱與項目）寫下來：名稱立刻可用，圖片抓到一張就能顯示一張
        let now_text = || chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
        let pre = IconIndex { game: game.into(), source: src.name.into(), home: src.home.into(), note: src.note.into(), updated_at: now_text(), entries: entries.clone(), failed: 0 };
        if let Ok(b) = serde_json::to_vec_pretty(&pre) {
            let _ = write_atomic(&dir.join("index.json"), &b);
        }
        let (done, failed) = (AtomicI64::new(0), AtomicI64::new(0));
        rep.stage(&format!("下載 {} 張圖片…", total));
        let one = |e: &mut IconEntry| {
            let name = file_name(e);
            let ok = !name.is_empty() && {
                let p = dir.join(&name);
                if std::fs::metadata(&p).map(|m| m.len() > 0).unwrap_or(false) {
                    true
                } else if !src.gap.is_zero() && !gap_sleep(src.gap) {
                    false
                } else {
                    match get(&e.url) {
                        Ok(b) if looks_like_image(&b).is_some() => write_atomic(&p, &b).is_ok(),
                        _ => false,
                    }
                }
            };
            if ok {
                e.file = name;
            } else {
                failed.fetch_add(1, Ordering::Relaxed);
            }
            let d = done.fetch_add(1, Ordering::Relaxed) + 1;
            rep.progress(d, total);
        };
        let par = if src.gap.is_zero() { 4 } else { 1 };
        let chunk = entries.len().div_ceil(par).max(1);
        std::thread::scope(|sc| {
            for part in entries.chunks_mut(chunk) {
                let one = &one;
                sc.spawn(move || {
                    for e in part {
                        if rep.cancelled() {
                            break;
                        }
                        one(e);
                    }
                });
            }
        });
        let idx = IconIndex { game: game.into(), source: src.name.into(), home: src.home.into(), note: src.note.into(), updated_at: now_text(), entries, failed: failed.load(Ordering::Relaxed) };
        let b = serde_json::to_vec_pretty(&idx).map_err(|e| e.to_string())?;
        write_atomic(&dir.join("index.json"), &b).map_err(|e| format!("寫入索引失敗：{e}"))?;
        if rep.cancelled() {
            return Err("已取消（已下載的圖片會保留）".into());
        }
        Ok(self.status(game))
    }

    /// 一次下載多款遊戲的圖鑑。逐款進行；某一款失敗（例如連不上）不影響其他款，結果逐款列出。
    /// 取消時立即停止並回傳到目前為止的結果。
    pub fn download_many(&self, games: &[String], get: Get, rep: &dyn Reporter, gap_sleep: &(dyn Fn(Duration) -> bool + Sync)) -> Vec<GameResult> {
        let mut out = vec![];
        let n = games.len();
        for (i, g) in games.iter().enumerate() {
            if rep.cancelled() {
                break;
            }
            let prefix = if n > 1 { format!("{}（{}/{}）", crate::db::game_name(g), i + 1, n) } else { String::new() };
            let pre = Prefixed { inner: rep, prefix };
            rep.progress(0, 0);
            let res = self.download(g, get, &pre, gap_sleep);
            let st = self.status(g);
            let mut r = GameResult { game: g.clone(), cached: st.cached, failed: st.failed, total: st.total, error: String::new() };
            if let Err(e) = res {
                if rep.cancelled() {
                    out.push(r);
                    break;
                }
                rep.warn(&format!("{}：{}", crate::db::game_name(g), e));
                r.error = e;
            } else if st.failed > 0 {
                rep.warn(&format!("{}：{} 張抓不到，可稍後重試", crate::db::game_name(g), st.failed));
            }
            out.push(r);
        }
        out
    }

    /// 從既有的圖片快取資料夾複製（只讀來源）。回傳複製的檔案數。
    pub fn import_from(&self, from: &Path) -> Result<(i64, IconSource), String> {
        let src = describe_source(from).ok_or("這個資料夾裡沒有可用的圖片快取（要有各遊戲的子資料夾與 index.json）")?;
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("建立快取資料夾失敗：{e}"))?;
        let n = crate::migrate::copy_icons(Path::new(&src.path), &self.dir);
        Ok((n, src))
    }
}

// ───────── 自動下載 ─────────

/// 單一遊戲的自動下載紀錄（存在 icons\auto.json，只在本機）。
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GameAuto {
    /// 上次成功讀到圖鑑的時間（Unix 秒）
    pub last_ok: i64,
    /// 上次嘗試的時間
    pub last_try: i64,
    /// 連續沒抓完的次數（決定下次重試要等多久）
    pub failures: u32,
    /// 上次沒抓完的原因
    pub last_error: String,
    /// 上次檢查後圖鑑裡仍然沒有的物品（避免為了同一個缺項反覆檢查）
    pub unknown_seen: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct AutoState {
    pub games: BTreeMap<String, GameAuto>,
}

/// 為什麼現在要抓這款遊戲。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// 還沒抓過
    First,
    /// 紀錄裡出現本機圖鑑沒有的角色或武器
    Unknown,
    /// 上次沒抓完
    Retry,
    /// 每日一次的圖鑑更新檢查
    Daily,
}

pub const DAY: i64 = 86_400;

/// 沒抓完之後要等多久才重試：5 分鐘、30 分鐘、2 小時，之後一天一次（不會無限密集重試）。
pub fn backoff(failures: u32) -> i64 {
    match failures {
        0 => 0,
        1 => 300,
        2 => 1_800,
        3 => 7_200,
        _ => DAY,
    }
}

/// 現在該不該抓這款遊戲。
pub fn due(now: i64, g: &GameAuto, has_index: bool, incomplete: bool, unknown_new: bool) -> Option<Why> {
    if g.failures > 0 && now - g.last_try < backoff(g.failures) {
        return None;
    }
    if !has_index {
        return Some(Why::First);
    }
    if unknown_new {
        return Some(Why::Unknown);
    }
    if incomplete {
        return Some(Why::Retry);
    }
    (now - g.last_ok.max(g.last_try) >= DAY).then_some(Why::Daily)
}

/// 有紀錄的遊戲與它紀錄裡出現過的物品（ID、名稱）。物品只在本機比對用。
pub type GameItems = (String, Vec<(String, String)>);

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct AutoOutcome {
    pub games: Vec<GameResult>,
    /// 從舊版留下的圖片快取搬入的檔案數
    pub imported: i64,
    /// 幾秒後值得再試一次（沒有待重試的就是 None）
    pub retry_in: Option<i64>,
}

impl IconCache {
    fn auto_path(&self) -> PathBuf {
        self.dir.join("auto.json")
    }

    pub fn load_auto(&self) -> AutoState {
        std::fs::read(self.auto_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save_auto(&self, st: &AutoState) {
        if std::fs::create_dir_all(&self.dir).is_ok() {
            if let Ok(b) = serde_json::to_vec_pretty(st) {
                let _ = write_atomic(&self.auto_path(), &b);
            }
        }
    }

    /// 紀錄裡有、但本機圖鑑（不論有沒有圖）完全沒有的物品。
    pub fn unknown_items(&self, game: &str, items: &[(String, String)]) -> Vec<String> {
        let Some(idx) = self.load_index(game) else { return vec![] };
        let ids: std::collections::HashSet<&str> = idx.entries.iter().map(|e| e.id.as_str()).collect();
        let names: std::collections::HashSet<&str> = idx.entries.iter().flat_map(|e| e.names.iter().map(String::as_str)).collect();
        let mut out: Vec<String> = items
            .iter()
            .filter(|(id, name)| !((!id.is_empty() && ids.contains(id.as_str())) || (!name.is_empty() && names.contains(name.as_str()))))
            .map(|(id, name)| if id.is_empty() { name.clone() } else { id.clone() })
            .filter(|k| !k.is_empty())
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// 哪些遊戲現在該抓（照傳入的順序，呼叫端把紀錄多的排前面）。
    pub fn auto_plan(&self, state: &AutoState, now: i64, games: &[GameItems]) -> Vec<(String, Why)> {
        let mut out = vec![];
        for (g, items) in games {
            if source(g).is_none() {
                continue;
            }
            let ga = state.games.get(g).cloned().unwrap_or_default();
            let has_index = self.load_index(g).is_some();
            let st = self.status(g);
            let unknown_new = self.unknown_items(g, items).iter().any(|k| !ga.unknown_seen.contains(k));
            if let Some(why) = due(now, &ga, has_index, st.total > st.cached, unknown_new) {
                // 資料表很大的來源：例行檢查與補抓拉長間隔（第一次與出現新物品不受限）
                let days = source(g).map(|s| s.refresh_days).unwrap_or(1);
                if days > 1 && matches!(why, Why::Daily | Why::Retry) && now - ga.last_ok.max(ga.last_try) < days * DAY {
                    continue;
                }
                out.push((g.clone(), why));
            }
        }
        out
    }

    /// 幾秒後有遊戲可以重試（只看上次沒抓完的）。
    pub fn retry_in(&self, state: &AutoState, now: i64, games: &[GameItems]) -> Option<i64> {
        games.iter().filter_map(|(g, _)| state.games.get(g)).filter(|a| a.failures > 0).map(|a| (a.last_try + backoff(a.failures) - now).max(1)).min()
    }

    /// 自動下載的一輪：先從本機既有的圖片快取搬（不連線），再抓該抓的遊戲的整份圖鑑。
    /// 失敗只記下來、之後照 backoff 重試，不回報錯誤給使用者。
    /// enabled 是設定裡的「自動下載圖片」；關閉時什麼都不做（不搬、不連線）。
    pub fn auto_run(&self, enabled: bool, now: i64, games: &[GameItems], sources: &[PathBuf], get: Get, rep: &dyn Reporter, gap_sleep: &(dyn Fn(Duration) -> bool + Sync)) -> AutoOutcome {
        let mut out = AutoOutcome::default();
        if !enabled {
            return out;
        }
        if games.iter().any(|(g, _)| source(g).is_some() && self.load_index(g).is_none()) {
            for src in sources {
                if let Ok((n, _)) = self.import_from(src) {
                    out.imported += n;
                }
            }
        }
        let mut state = self.load_auto();
        let plan = self.auto_plan(&state, now, games);
        let n = plan.len();
        for (i, (g, _why)) in plan.iter().enumerate() {
            if rep.cancelled() {
                break;
            }
            let pre = Prefixed { inner: rep, prefix: if n > 1 { format!("{}（{}/{}）", crate::db::game_name(g), i + 1, n) } else { crate::db::game_name(g) } };
            rep.progress(0, 0);
            let res = self.download(g, get, &pre, gap_sleep);
            if rep.cancelled() {
                break;
            }
            let st = self.status(g);
            let items = games.iter().find(|(x, _)| x == g).map(|(_, it)| it.as_slice()).unwrap_or(&[]);
            let ga = state.games.entry(g.clone()).or_default();
            ga.last_try = now;
            let mut r = GameResult { game: g.clone(), cached: st.cached, failed: st.failed, total: st.total, error: String::new() };
            match res {
                Ok(_) => {
                    ga.last_ok = now;
                    ga.failures = if st.failed > 0 { ga.failures + 1 } else { 0 };
                    ga.last_error = if st.failed > 0 { format!("{} 張抓不到", st.failed) } else { String::new() };
                }
                Err(e) => {
                    ga.failures += 1;
                    ga.last_error = e.clone();
                    r.error = e;
                }
            }
            ga.unknown_seen = self.unknown_items(g, items);
            self.save_auto(&state);
            out.games.push(r);
        }
        out.retry_in = self.retry_in(&state, now, games);
        out
    }

    /// 快取占用的空間：（檔案數, 位元組）。
    pub fn usage(&self) -> (i64, u64) {
        let (mut files, mut bytes) = (0, 0);
        for g in crate::games::GAME_ORDER {
            let Ok(rd) = std::fs::read_dir(self.dir.join(g)) else { continue };
            for e in rd.flatten() {
                if let Ok(m) = e.metadata() {
                    if m.is_file() {
                        files += 1;
                        bytes += m.len();
                    }
                }
            }
        }
        (files, bytes)
    }

    /// 清除圖片快取（只刪本程式 icons 資料夾裡各遊戲的檔案與自動下載紀錄）。回傳刪掉的檔案數。
    pub fn clear(&self) -> i64 {
        let mut n = 0;
        for g in crate::games::GAME_ORDER {
            let dir = self.dir.join(g);
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                if e.path().is_file() && std::fs::remove_file(e.path()).is_ok() {
                    n += 1;
                }
            }
            let _ = std::fs::remove_dir(&dir);
        }
        let _ = std::fs::remove_file(self.auto_path());
        n
    }
}

pub const ERR_OFFLINE: &str = "連不上圖片來源（可能沒有網路）";

/// 正式下載：固定 User-Agent，不帶 Cookie、Referer 或帳號資訊；只連允許清單內的主機。
pub fn http_get(client: &reqwest::blocking::Client, url: &str) -> Result<Vec<u8>, String> {
    let u = url::Url::parse(url).map_err(|_| "網址無效".to_string())?;
    if u.scheme() != "https" || !ALLOWED_HOSTS.contains(&u.host_str().unwrap_or("")) {
        return Err("不在允許的圖片來源".into());
    }
    let resp = client.get(url).header("User-Agent", "LuckLedger-icon-cache/1.0").send().map_err(|_| ERR_OFFLINE.to_string())?;
    if resp.status().as_u16() != 200 {
        return Err(format!("下載失敗（HTTP {}）", resp.status().as_u16()));
    }
    let b = resp.bytes().map_err(|_| "下載失敗".to_string())?;
    // 圖片最多 8 MB；圖鑑索引（JSON）可以比較大：明日方舟台服的 character_table.json 約 20 MB
    let cap = if u.path().ends_with(".json") { 48 << 20 } else { 8 << 20 };
    if b.len() > cap {
        return Err("檔案過大".into());
    }
    Ok(b.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::NullReporter;
    use std::sync::atomic::AtomicBool;
    use std::sync::Mutex;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0000000000";

    #[test]
    fn variants_and_names() {
        assert_eq!(silver_name_variants("『灰姑娘』"), vec!["『灰姑娘』", "灰姑娘"]);
        assert_eq!(silver_name_variants("阿芙·女僕"), vec!["阿芙·女僕", "阿芙"]);
        assert_eq!(file_name(&IconEntry { id: "1102".into(), kind: "char".into(), url: "https://x/a/b.webp?x=1".into(), ..Default::default() }), "char_1102.webp");
        assert_eq!(file_name(&IconEntry { id: "../x".into(), kind: "char".into(), url: "u".into(), ..Default::default() }), "");
    }

    #[test]
    fn download_hsr_catalog_offline() {
        let dir = tempfile::tempdir().unwrap();
        let cache = IconCache { dir: dir.path().into() };
        let get = |u: &str| -> Result<Vec<u8>, String> {
            if u.ends_with("cht/characters.json") {
                Ok(r#"{"1102":{"id":"1102","name":"希兒","rarity":5,"icon":"icon/character/1102.png"},"1001":{"id":"1001","name":"三月七","rarity":4,"icon":"icon/character/1001.png"}}"#.as_bytes().to_vec())
            } else if u.ends_with("en/characters.json") {
                Ok(br#"{"1102":{"id":"1102","name":"Seele","rarity":5,"icon":"x"}}"#.to_vec())
            } else if u.ends_with(".json") {
                Ok(b"{}".to_vec())
            } else if u.ends_with("1102.png") {
                Ok(PNG.to_vec())
            } else {
                Ok(b"<html>not image</html>".to_vec())
            }
        };
        let st = cache.download(GAME_HSR, &get, &NullReporter::default(), &|_| true).unwrap();
        assert_eq!(st.cached, 1);
        assert_eq!(st.failed, 1);
        assert_eq!(st.total, 2);
        assert_eq!(st.names.get("1001").map(String::as_str), Some("三月七"), "沒圖的物品也要有名稱");
        assert_eq!(st.by_name.get("Seele").map(String::as_str), Some("char_1102.png"));
        assert!(cache.read(GAME_HSR, "char_1102.png").is_some());
        assert!(cache.read(GAME_HSR, "index.json").is_none());
        assert!(cache.read(GAME_HSR, "..\\x.png").is_none());
    }

    #[test]
    fn many_games_partial_failure_and_import() {
        let dir = tempfile::tempdir().unwrap();
        let cache = IconCache { dir: dir.path().join("a") };
        // 星鐵正常、終末地連不上：星鐵照樣完成，終末地回報錯誤
        let get = |u: &str| -> Result<Vec<u8>, String> {
            if u.contains("ArkMetaData") {
                Err(ERR_OFFLINE.into())
            } else if u.ends_with("cht/characters.json") {
                Ok(r#"{"1102":{"id":"1102","name":"希兒","rarity":5,"icon":"icon/character/1102.png"}}"#.as_bytes().to_vec())
            } else if u.ends_with(".json") {
                Ok(b"{}".to_vec())
            } else {
                Ok(PNG.to_vec())
            }
        };
        let rep = NullReporter::default();
        let res = cache.download_many(&[GAME_ENDFIELD.to_string(), GAME_HSR.to_string()], &get, &rep, &|_| true);
        assert_eq!(res.len(), 2);
        assert_eq!(res[0].error, ERR_OFFLINE);
        assert_eq!((res[1].cached, res[1].failed, res[1].error.as_str()), (1, 0, ""));
        assert!(rep.log.lock().unwrap().iter().any(|l| l.starts_with("warn:終末地")));

        // 匯入既有快取：選到上一層（含 icons 子資料夾）也可以；來源不變
        let outer = dir.path().join("old");
        std::fs::create_dir_all(outer.join("icons")).unwrap();
        crate::migrate::copy_icons(&cache.dir, &outer.join("icons"));
        let src = describe_source(&outer).unwrap();
        assert_eq!(src.games.get(GAME_HSR), Some(&1));
        let fresh = IconCache { dir: dir.path().join("b") };
        let (n, _) = fresh.import_from(&outer).unwrap();
        assert_eq!(n, 2, "一張圖加一份索引");
        assert_eq!(fresh.status(GAME_HSR).cached, 1);
        assert!(fresh.import_from(&dir.path().join("nothing")).is_err());

        // 取消：不再開始下一款
        let rep = NullReporter::default();
        rep.cancel.store(true, Ordering::Relaxed);
        assert!(cache.download_many(&[GAME_HSR.to_string()], &get, &rep, &|_| true).is_empty());
    }

    /// 假的星鐵圖鑑來源：chars 是圖鑑裡有的角色 ID；fail 裡的 ID 圖片抓不到；offline 時全部連不上。記下所有請求的網址。
    struct FakeNet {
        chars: Mutex<Vec<&'static str>>,
        fail: Mutex<Vec<&'static str>>,
        offline: AtomicBool,
        seen: Mutex<Vec<String>>,
    }

    impl FakeNet {
        fn new(chars: &[&'static str]) -> FakeNet {
            FakeNet { chars: Mutex::new(chars.to_vec()), fail: Mutex::new(vec![]), offline: AtomicBool::new(false), seen: Mutex::new(vec![]) }
        }
        fn get(&self, u: &str) -> Result<Vec<u8>, String> {
            self.seen.lock().unwrap().push(u.to_string());
            if self.offline.load(Ordering::Relaxed) {
                return Err(ERR_OFFLINE.into());
            }
            if u.ends_with("cht/characters.json") {
                let body: Vec<String> = self.chars.lock().unwrap().iter().map(|id| format!(r#""{id}":{{"id":"{id}","name":"角色{id}","rarity":5,"icon":"icon/character/{id}.png"}}"#)).collect();
                return Ok(format!("{{{}}}", body.join(",")).into_bytes());
            }
            if u.ends_with(".json") {
                return Ok(b"{}".to_vec());
            }
            if self.fail.lock().unwrap().iter().any(|id| u.ends_with(&format!("{id}.png"))) {
                return Err("下載失敗（HTTP 404）".into());
            }
            Ok(PNG.to_vec())
        }
        fn count(&self) -> usize {
            self.seen.lock().unwrap().len()
        }
    }

    fn hsr(items: &[(&str, &str)]) -> Vec<GameItems> {
        vec![(GAME_HSR.to_string(), items.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect())]
    }

    const T0: i64 = 1_800_000_000;

    #[test]
    fn auto_first_launch_then_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let cache = IconCache { dir: dir.path().into() };
        let net = FakeNet::new(&["1001", "1102"]);
        let games = hsr(&[("1102", "角色1102")]);
        let rep = NullReporter::default();
        // 首次啟動：有紀錄的遊戲還沒抓過 → 抓整份圖鑑
        assert_eq!(cache.auto_plan(&cache.load_auto(), T0, &games), vec![(GAME_HSR.to_string(), Why::First)]);
        let out = cache.auto_run(true, T0, &games, &[], &|u| net.get(u), &rep, &|_| true);
        assert_eq!((out.games[0].cached, out.games[0].failed, out.retry_in), (2, 0, None));
        assert_eq!(cache.status(GAME_HSR).cached, 2, "沒擁有的角色也要抓（整份圖鑑）");
        // 抓完後一天內不再連線
        let before = net.count();
        assert!(cache.auto_plan(&cache.load_auto(), T0 + 3600, &games).is_empty());
        assert!(cache.auto_run(true, T0 + 3600, &games, &[], &|u| net.get(u), &rep, &|_| true).games.is_empty());
        assert_eq!(net.count(), before);
        // 滿一天：做一次圖鑑更新檢查
        assert_eq!(cache.auto_plan(&cache.load_auto(), T0 + DAY, &games), vec![(GAME_HSR.to_string(), Why::Daily)]);
        // 沒有紀錄的遊戲不抓
        assert!(cache.auto_plan(&cache.load_auto(), T0, &[]).is_empty());
    }

    #[test]
    fn auto_offline_backs_off_and_recovers() {
        let dir = tempfile::tempdir().unwrap();
        let cache = IconCache { dir: dir.path().into() };
        let net = FakeNet::new(&["1102"]);
        net.offline.store(true, Ordering::Relaxed);
        let games = hsr(&[("1102", "角色1102")]);
        let rep = NullReporter::default();
        let run = |now: i64| cache.auto_run(true, now, &games, &[], &|u| net.get(u), &rep, &|_| true);
        // 離線：安靜地記下失敗，沒有圖片，告訴呼叫端 5 分鐘後再試
        let out = run(T0);
        assert_eq!(out.games[0].error, ERR_OFFLINE);
        assert_eq!(out.retry_in, Some(300));
        assert_eq!(cache.status(GAME_HSR).cached, 0);
        // 還沒到時間就不會再連線
        let n = net.count();
        assert!(run(T0 + 200).games.is_empty());
        assert_eq!(net.count(), n);
        // 一直離線：間隔越拉越長，最後一天一次（不會無限密集重試）
        let mut now = T0;
        let mut waits = vec![];
        for _ in 0..5 {
            let wait = cache.retry_in(&cache.load_auto(), now, &games).unwrap();
            waits.push(wait);
            now += wait;
            assert_eq!(run(now).games.len(), 1);
        }
        assert_eq!(waits, vec![300, 1800, 7200, DAY, DAY]);
        // 恢復連線：下一次到時間就抓好，之後不再重試
        net.offline.store(false, Ordering::Relaxed);
        now += DAY;
        let out = run(now);
        assert_eq!((out.games[0].cached, out.retry_in), (1, None));
        assert_eq!(cache.load_auto().games[GAME_HSR].failures, 0);
    }

    #[test]
    fn auto_partial_failure_retries_only_missing() {
        let dir = tempfile::tempdir().unwrap();
        let cache = IconCache { dir: dir.path().into() };
        let net = FakeNet::new(&["1001", "1102", "1203"]);
        net.fail.lock().unwrap().push("1203");
        let games = hsr(&[("1102", "角色1102")]);
        let rep = NullReporter::default();
        let out = cache.auto_run(true, T0, &games, &[], &|u| net.get(u), &rep, &|_| true);
        assert_eq!((out.games[0].cached, out.games[0].failed, out.retry_in), (2, 1, Some(300)));
        // 沒抓到的照樣有名稱可顯示
        assert_eq!(cache.status(GAME_HSR).names.get("1203").map(String::as_str), Some("角色1203"));
        // 下載到一半（索引還沒記下檔名）時，已經在磁碟上的圖片就算數，畫面可以一張一張換上
        let mut idx = cache.load_index(GAME_HSR).unwrap();
        idx.entries.iter_mut().for_each(|e| e.file.clear());
        std::fs::write(cache.dir.join(GAME_HSR).join("index.json"), serde_json::to_vec(&idx).unwrap()).unwrap();
        let st = cache.status(GAME_HSR);
        assert_eq!((st.cached, st.by_id.get("1102").map(String::as_str)), (2, Some("char_1102.png")));
        // 重試時只下載缺的那一張
        net.fail.lock().unwrap().clear();
        net.seen.lock().unwrap().clear();
        let out = cache.auto_run(true, T0 + 300, &games, &[], &|u| net.get(u), &rep, &|_| true);
        assert_eq!((out.games[0].cached, out.games[0].failed, out.retry_in), (3, 0, None));
        let imgs: Vec<String> = net.seen.lock().unwrap().iter().filter(|u| u.ends_with(".png")).cloned().collect();
        assert_eq!(imgs.len(), 1);
        assert!(imgs[0].ends_with("1203.png"));
    }

    #[test]
    fn auto_new_character_refetches_whole_catalog_without_leaking() {
        let dir = tempfile::tempdir().unwrap();
        let cache = IconCache { dir: dir.path().into() };
        let net = FakeNet::new(&["1001", "1102"]);
        let rep = NullReporter::default();
        cache.auto_run(true, T0, &hsr(&[("1102", "角色1102")]), &[], &|u| net.get(u), &rep, &|_| true);
        // 圖鑑新增了兩個角色，其中 1305 出現在紀錄裡 → 不用等到隔天就補抓
        net.chars.lock().unwrap().extend(["1305", "1306"]);
        let games = hsr(&[("1102", "角色1102"), ("1305", "角色1305")]);
        assert_eq!(cache.auto_plan(&cache.load_auto(), T0 + 600, &games), vec![(GAME_HSR.to_string(), Why::Unknown)]);
        net.seen.lock().unwrap().clear();
        let out = cache.auto_run(true, T0 + 600, &games, &[], &|u| net.get(u), &rep, &|_| true);
        assert_eq!(out.games[0].cached, 4);
        // 隱私：補抓的是圖鑑裡本機缺的全部項目（1305 與沒擁有的 1306），不是只抓擁有的那個
        let mut imgs: Vec<String> = net.seen.lock().unwrap().iter().filter(|u| u.ends_with(".png")).map(|u| u.rsplit('/').next().unwrap().to_string()).collect();
        imgs.sort();
        assert_eq!(imgs, vec!["1305.png", "1306.png"]);
        // 請求的網址只跟圖鑑有關，網址裡不會出現紀錄內容以外的東西（沒有查詢參數）
        assert!(net.seen.lock().unwrap().iter().all(|u| !u.contains('?')));
        // 換一組紀錄，從頭抓時送出的請求完全相同
        let other = tempfile::tempdir().unwrap();
        let c2 = IconCache { dir: other.path().into() };
        let (n1, n2) = (FakeNet::new(&["1001", "1102"]), FakeNet::new(&["1001", "1102"]));
        c2.auto_run(true, T0, &hsr(&[("1001", "角色1001")]), &[], &|u| n1.get(u), &rep, &|_| true);
        let other2 = tempfile::tempdir().unwrap();
        IconCache { dir: other2.path().into() }.auto_run(true, T0, &hsr(&[("1102", "角色1102")]), &[], &|u| n2.get(u), &rep, &|_| true);
        let sorted = |n: &FakeNet| {
            let mut v = n.seen.lock().unwrap().clone();
            v.sort();
            v
        };
        assert_eq!(sorted(&n1), sorted(&n2), "擁有的角色不同，送出的請求必須一樣");
        // 圖鑑裡根本沒有的物品：檢查過一次就記住，不會每次啟動都重抓
        let games = hsr(&[("9999", "圖鑑沒有的東西")]);
        assert_eq!(cache.auto_plan(&cache.load_auto(), T0 + 900, &games), vec![(GAME_HSR.to_string(), Why::Unknown)]);
        cache.auto_run(true, T0 + 900, &games, &[], &|u| net.get(u), &rep, &|_| true);
        assert!(cache.auto_plan(&cache.load_auto(), T0 + 1200, &games).is_empty());
    }

    #[test]
    fn auto_imports_old_cache_first_and_usage_clear() {
        let dir = tempfile::tempdir().unwrap();
        let old = IconCache { dir: dir.path().join("old") };
        let net = FakeNet::new(&["1001", "1102"]);
        let rep = NullReporter::default();
        old.auto_run(true, T0, &hsr(&[]), &[], &|u| net.get(u), &rep, &|_| true);
        // 新程式：本機有舊版留下的圖片 → 先搬（不下載圖片），只做一次圖鑑檢查
        let cache = IconCache { dir: dir.path().join("new") };
        net.seen.lock().unwrap().clear();
        let out = cache.auto_run(true, T0, &hsr(&[]), std::slice::from_ref(&old.dir), &|u| net.get(u), &rep, &|_| true);
        assert!(out.imported >= 3);
        assert_eq!(cache.status(GAME_HSR).cached, 2);
        assert!(net.seen.lock().unwrap().iter().all(|u| u.ends_with(".json")), "圖片已從舊版搬入，不該再下載");
        // 占用空間與清除
        let (files, bytes) = cache.usage();
        assert!(files >= 3 && bytes > 0);
        assert_eq!(cache.clear(), files);
        assert_eq!(cache.usage(), (0, 0));
        assert_eq!(cache.status(GAME_HSR).cached, 0);
        assert!(cache.load_auto().games.is_empty());
    }

    #[test]
    fn auto_switched_off_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let cache = IconCache { dir: dir.path().join("new") };
        let old = IconCache { dir: dir.path().join("old") };
        let net = FakeNet::new(&["1102"]);
        let rep = NullReporter::default();
        old.auto_run(true, T0, &hsr(&[]), &[], &|u| net.get(u), &rep, &|_| true);
        net.seen.lock().unwrap().clear();
        // 開關關閉：不連線、不從舊版搬、不建立任何檔案
        let out = cache.auto_run(false, T0, &hsr(&[("1102", "角色1102")]), std::slice::from_ref(&old.dir), &|u| net.get(u), &rep, &|_| true);
        assert!(out.games.is_empty() && out.imported == 0 && out.retry_in.is_none());
        assert_eq!(net.count(), 0);
        assert!(!cache.dir.exists());
        // 重新打開後照常抓
        let out = cache.auto_run(true, T0, &hsr(&[("1102", "角色1102")]), &[], &|u| net.get(u), &rep, &|_| true);
        assert_eq!(out.games[0].cached, 1);
    }

    #[test]
    fn due_rules() {
        let fresh = GameAuto { last_ok: T0, last_try: T0, ..Default::default() };
        assert_eq!(due(T0 + 10, &GameAuto::default(), false, false, false), Some(Why::First));
        assert_eq!(due(T0 + 10, &fresh, true, false, false), None);
        assert_eq!(due(T0 + 10, &fresh, true, false, true), Some(Why::Unknown));
        assert_eq!(due(T0 + 10, &fresh, true, true, false), Some(Why::Retry));
        assert_eq!(due(T0 + DAY, &fresh, true, false, false), Some(Why::Daily));
        let failed = GameAuto { last_try: T0, failures: 2, ..Default::default() };
        assert_eq!(due(T0 + 1799, &failed, false, true, true), None, "重試間隔內什麼理由都不連線");
        assert_eq!(due(T0 + 1800, &failed, false, true, false), Some(Why::First));
    }

    #[test]
    fn new_game_catalogs_offline() {
        let get = |u: &str| -> Result<Vec<u8>, String> {
            let body = if u.ends_with("gi/locs.json") {
                r#"{"zh-tw":{"1":"神里綾華","2":"霧切之迴光"},"zh-cn":{"1":"神里绫华"},"en":{"1":"Kamisato Ayaka"}}"#
            } else if u.ends_with("gi/avatars.json") {
                r#"{"10000002":{"SideIconName":"/ui/UI_AvatarIcon_Side_Ayaka.png","QualityType":"QUALITY_ORANGE","NameTextMapHash":1},
                    "10000005-504":{"SideIconName":"/ui/x.png","QualityType":"QUALITY_ORANGE","NameTextMapHash":9}}"#
            } else if u.ends_with("gi/weapons.json") {
                r#"{"11509":{"Rarity":5,"Icon":"/ui/UI_EquipIcon_Sword_Narukami.png","NameTextMapHash":2},"11101":{"Rarity":1,"Icon":"/ui/a.png","NameTextMapHash":3}}"#
            } else if u.ends_with("zh-Hant/character") {
                r#"{"roleList":[{"Id":1402,"Name":"秧秧","QualityId":4,"RoleHeadIcon":"https://api-v2.encore.moe/resource/T_IconRoleHead256_1_UI.webp"},
                    {"Id":9,"Name":"壞","QualityId":5,"RoleHeadIcon":"https://evil.example.com/a.webp"}]}"#
            } else if u.ends_with("zh-Hans/character") {
                r#"{"roleList":[{"Id":1402,"Name":"秧秧","QualityId":4,"RoleHeadIcon":"x"}]}"#
            } else if u.ends_with("/weapon") {
                r#"{"weapons":[{"Id":21010074,"Name":"紋秋","QualityId":4,"Icon":"https://api-v2.encore.moe/resource/T_IconWeapon21010074_UI.webp"}]}"#
            } else if u.ends_with("character_table.json") {
                r#"{"char_002_amiya":{"name":"阿米婭","appellation":"Amiya","rarity":"TIER_5","profession":"CASTER","isNotObtainable":false},
                    "char_124_kroos":{"name":"克洛絲","appellation":"Kroos","rarity":"TIER_3","profession":"SNIPER","isNotObtainable":false},
                    "char_285_medic2":{"name":"Lancet-2","appellation":"Lancet-2","rarity":"TIER_1","profession":"MEDIC","isNotObtainable":true},
                    "token_10000_silent_healrb":{"name":"x","rarity":"TIER_1","profession":"TOKEN"}}"#
            } else {
                return Err(format!("沒預期的網址 {u}"));
            };
            Ok(body.as_bytes().to_vec())
        };
        let gi = fetch_catalog(GAME_GENSHIN, &get).unwrap();
        assert_eq!(gi.len(), 2, "主角造型與 1★ 武器不收");
        assert_eq!(gi[0].url, "https://enka.network/ui/UI_AvatarIcon_Ayaka.png");
        assert_eq!(gi[0].names, vec!["神里綾華", "神里绫华", "Kamisato Ayaka"]);
        let ww = fetch_catalog(GAME_WUWA, &get).unwrap();
        assert_eq!(ww.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), vec!["1402", "21010074"], "白名單外的圖片網址不收");
        assert_eq!(ww[0].names, vec!["秧秧"]);
        let ak = fetch_catalog(GAME_ARKNIGHTS, &get).unwrap();
        assert_eq!(ak.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), vec!["char_002_amiya", "char_124_kroos"], "3★ 也收（日服紀錄靠 ID 對名稱），1★ 與召喚物不收");
        assert_eq!(ak[0].url, format!("{AK_AVATAR}char_002_amiya.png"));
        assert_eq!(ak[0].rarity, 5);
        // 明日方舟資料表很大：每天的例行檢查改成一週一次
        let dir = tempfile::tempdir().unwrap();
        let cache = IconCache { dir: dir.path().into() };
        let idx = IconIndex { game: GAME_ARKNIGHTS.into(), source: String::new(), home: String::new(), note: String::new(), updated_at: String::new(), entries: vec![], failed: 0 };
        std::fs::create_dir_all(cache.dir.join(GAME_ARKNIGHTS)).unwrap();
        std::fs::write(cache.dir.join(GAME_ARKNIGHTS).join("index.json"), serde_json::to_vec(&idx).unwrap()).unwrap();
        let mut st = AutoState::default();
        st.games.insert(GAME_ARKNIGHTS.into(), GameAuto { last_ok: T0, last_try: T0, ..Default::default() });
        let games = vec![(GAME_ARKNIGHTS.to_string(), vec![])];
        assert!(cache.auto_plan(&st, T0 + 3 * DAY, &games).is_empty());
        assert_eq!(cache.auto_plan(&st, T0 + 7 * DAY, &games), vec![(GAME_ARKNIGHTS.to_string(), Why::Daily)]);
    }

    #[test]
    fn only_allowed_hosts() {
        let c = crate::http::client();
        assert!(http_get(&c, "https://evil.example.com/a.png").is_err());
        assert!(http_get(&c, "http://enka.network/a.png").is_err());
    }
}
