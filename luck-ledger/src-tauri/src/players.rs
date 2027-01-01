//! 公開抽卡追蹤網站的玩家統計（自願上傳者的樣本），照網頁上寫的數字原樣記錄，不推估。
//! 資料與 Go 版 players.go 相同（2026-12-22 查詢），每筆附網址、查詢日期與樣本數。

use crate::games::{GAME_ENDFIELD, GAME_HSR, GAME_SILVER, GAME_ZZZ};
use crate::stats::PoolStats;
use serde::Serialize;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlayerAvg {
    pub site: String,
    pub url: String,
    pub date: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub data_date: String,
    pub scope: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub players: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub players_text: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub pulls: i64,
    #[serde(skip_serializing_if = "is_zero_f")]
    pub avg_pity: f64,
    #[serde(skip_serializing_if = "is_zero_f")]
    pub rate: f64,
    #[serde(skip_serializing_if = "is_zero_f")]
    pub win_rate: f64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub win_text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}
fn is_zero_f(v: &f64) -> bool {
    *v == 0.0
}

pub const PLAYERS_QUERIED: &str = "2026-12-22";
pub const URL_SRS: &str = "https://starrailstation.com/en/warp#global";
pub const URL_EFB: &str = "https://www.enfieldbuild.com/pull-stats";
pub const URL_EFP: &str = "https://endfieldplus.com/tracker/overall";
pub const URL_SPT: &str = "https://silverpalacetools.com/tracker/overall";
/// 白銀之城不拿公開網站的平均抽數當對照（0.5.1 起）。
const NOTE_SILVER: &str = "SilverPalaceTools 有公開的玩家平均，但不能直接和你的數字或理論值比較：它只算已經出的五星、沒算還沒出的抽數，遊戲 2026-12-14 才開服，長的間隔多半還沒完成，平均會明顯偏低（例如限時劇目 43.3 抽，官方綜合機率換算是 71.4 抽）；樣本又是自願上傳的玩家。所以這裡不列它的數字，評價只和官方機率的理論值比較。想看原始數字請到網站。";

#[allow(clippy::too_many_arguments)]
fn p(site: &str, url: &str, data_date: &str, scope: &str, players: i64, players_text: &str, pulls: i64, avg: f64, rate: f64, win: f64, win_text: &str, note: &str) -> PlayerAvg {
    PlayerAvg {
        site: site.into(),
        url: url.into(),
        date: PLAYERS_QUERIED.into(),
        data_date: data_date.into(),
        scope: scope.into(),
        players,
        players_text: players_text.into(),
        pulls,
        avg_pity: avg,
        rate,
        win_rate: win,
        win_text: win_text.into(),
        note: note.into(),
    }
}

/// 以「遊戲|native_type」查玩家統計。
pub fn player_stats(game: &str, native: &str) -> Option<Vec<PlayerAvg>> {
    const SRS: &str = "Star Rail Station";
    const EFB: &str = "enfieldbuild（EndfieldPlus 快照）";
    const D: &str = "2026-10-20";
    const SAMPLE: &str = "網站沒有活動躍遷的歷來合計；這一期樣本少。";
    let all_weapons = || p(EFB, URL_EFB, D, "所有武器卡池合計（All Weapons）", 13321, "", 3130050, 17.6, 5.19, 29.38, "", "");
    let v = match (game, native) {
        (GAME_HSR, "1") => vec![p(SRS, URL_SRS, "", "群星躍遷歷來合計", 1180710, "", 290496645, 0.0, 1.77, 0.0, "", "")],
        (GAME_HSR, "11") => vec![p(SRS, URL_SRS, "", "僅最新一期角色活動躍遷（Indelible Coterie: Jing Yuan）", 503, "", 27059, 0.0, 1.75, 55.83, "", SAMPLE)],
        (GAME_HSR, "12") => vec![p(SRS, URL_SRS, "", "僅最新一期光錐活動躍遷（Coalesced Truths: Before Dawn）", 306, "", 10718, 0.0, 2.07, 73.96, "", SAMPLE)],
        (GAME_HSR, "21") => vec![p(SRS, URL_SRS, "", "聯動角色躍遷（Of the Beginning, Enuma Elish）", 8486, "", 746056, 0.0, 1.67, 57.58, "", "")],
        (GAME_HSR, "22") => vec![p(SRS, URL_SRS, "", "聯動光錐躍遷（Age of Gods Golden Gate）", 3162, "", 105124, 0.0, 2.09, 79.59, "", "")],
        (GAME_ENDFIELD, "E_CharacterGachaPoolType_Special") => vec![
            p(EFB, URL_EFB, D, "13 期特許尋訪，依各期樣本加權，不含免費抽", 0, "各期 418–9,229 人", 5918374, 47.0, 0.0, 0.0, "各期 56.33%–60.43%",
                "網頁沒有不歪率的合計；範圍不含來源自己標錯 UP 的 2 期（Yvonne、Gilberta 首期）。"),
            p("EndfieldPlus", URL_EFP, "", "僅當期卡池（Kay）", 1870, "", 119757, 46.0, 0.0, 53.18, "", ""),
        ],
        (GAME_ENDFIELD, "E_CharacterGachaPoolType_Joint") => vec![p(EFB, URL_EFB, D, "Festival Headhunting", 9130, "", 299068, 0.0, 1.29, 0.0, "", "網頁沒有這個卡池的平均抽數與不歪率。")],
        (GAME_ENDFIELD, "E_CharacterGachaPoolType_Standard") => vec![p(EFB, URL_EFB, D, "Basic Headhunting", 13398, "", 1206502, 0.0, 1.75, 0.0, "", "網頁沒有這個卡池的平均抽數。")],
        (GAME_ENDFIELD, "E_CharacterGachaPoolType_Beginner") => vec![p(EFB, URL_EFB, D, "New Horizons Headhunting", 5225, "", 203940, 0.0, 2.70, 0.0, "", "網頁沒有這個卡池的平均抽數。")],
        (GAME_ENDFIELD, "weapon_special") | (GAME_ENDFIELD, "weapon_rerun") => vec![all_weapons()],
        (GAME_ENDFIELD, "weapon_constant") => vec![p(EFB, URL_EFB, D, "Basic Weapon", 7150, "", 252670, 14.4, 4.91, 32.21, "", "")],
        _ => return None,
    };
    Some(v)
}

pub fn players_none(game: &str) -> String {
    match game {
        GAME_ZZZ => format!("查不到公開的全服統計（{PLAYERS_QUERIED} 查詢）：zzz.rng.moe 只顯示個人匯入的統計；signaltracker.gg 的全服統計頁被 robots.txt 禁止自動讀取，因此沒有讀取；stardb.gg 只有個人統計。只用理論值比較。"),
        GAME_HSR => "Star Rail Station 只公開各期與群星躍遷的統計；這個卡池沒有對應的數字，只用理論值比較。".into(),
        GAME_ENDFIELD => "enfieldbuild／EndfieldPlus 沒有這個卡池的統計，只用理論值比較。".into(),
        GAME_SILVER => NOTE_SILVER.into(),
        _ => String::new(),
    }
}

/// 玩家平均說明附帶的網址（只有白銀之城：附來源連結，但不列數字）。
pub fn players_note_url(game: &str) -> &'static str {
    match game {
        GAME_SILVER => URL_SPT,
        _ => "",
    }
}

pub fn attach_players(stats: &mut [PoolStats]) {
    for ps in stats.iter_mut() {
        match player_stats(&ps.game, &ps.pool_type) {
            Some(p) => ps.players = p,
            None => {
                ps.players_note = players_none(&ps.game);
                ps.players_note_url = players_note_url(&ps.game).into();
            }
        }
    }
}

/// 介面可以用瀏覽器開啟的外部網址（只限這份清單，避免網頁內容要求開任意網址）。
pub fn allowed_external(url: &str) -> bool {
    const LIST: &[&str] = &[
        URL_SRS,
        URL_EFB,
        URL_EFP,
        URL_SPT,
        "https://user.gryphline.com/",
        "https://user.hypergryph.com/",
        "https://web-api.gryphline.com/cookie_store/account_token",
        "https://web-api.hypergryph.com/account/info/hg",
        "https://github.com/bhaoo/ArkMetaData",
        "https://github.com/Mar-7th/StarRailRes",
        "https://github.com/EnkaNetwork/API-docs",
        "https://github.com/Gaiiiaaa-GH/ZZZdle-Assets",
        "https://silverpalace.elementagames.com/zh-tw/roles",
        "https://silverpalace.elementagames.com/zh-tw/newsDetail?id=375",
        "https://silverpalace.elementagames.com/zh-tw/newsDetail?id=387",
        "https://github.com/lgou2w/HoYo.Gacha",
        "https://silverpalacepity.com/pull-tracker",
        "https://gamewith.net/akendfield/72373",
    ];
    LIST.contains(&url)
}
