//! 開啟程式時自動更新紀錄：決定這次要更新哪些帳號。
//! 0.2.2 就有的終末地、絕區零、星穹鐵道照舊預設開；0.3.0 新加的原神、鳴潮、明日方舟
//! 要等使用者自己成功更新過一次才加入（白銀之城一鍵讀取、異環匯入一律手動）。
//! 每款遊戲只更新總覽上代表的帳號（上次選的那個，沒有就第一個），跟「全部更新」一致；
//! 絕區零與星穹鐵道從遊戲快取讀網址，快取只會有最近開過紀錄頁的那個帳號。

use crate::db::Account;
use crate::games::{self, AutoMode, GAME_ARKNIGHTS, GAME_ARKNIGHTS_YOSTAR, GAME_ENDFIELD, GAME_GENSHIN, GAME_HSR, GAME_WUWA, GAME_ZZZ};
use crate::shell::Settings;
use chrono::NaiveDateTime;
use serde::Serialize;

pub const AUTO_GAMES: [&str; 7] = [GAME_ENDFIELD, GAME_ZZZ, GAME_HSR, GAME_GENSHIN, GAME_WUWA, GAME_ARKNIGHTS, GAME_ARKNIGHTS_YOSTAR];
/// 距離上次成功更新不到這麼久就略過
pub const MIN_GAP_SECS: i64 = 3600;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AutoItem {
    pub game: String,
    pub account_id: i64,
    /// true：這次要更新；false：略過（原因在 reason）
    pub run: bool,
    pub reason: String,
}

fn parse_local(s: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s.trim(), "%Y-%m-%d %H:%M:%S").ok()
}

/// 依設定、帳號與現在時間排出這次的計畫。沒有任何帳號時回傳空清單（不連線）。
pub fn plan(settings: &Settings, accounts: &[Account], now: NaiveDateTime) -> Vec<AutoItem> {
    if !settings.auto_sync {
        return vec![];
    }
    let mut out = vec![];
    for g in AUTO_GAMES {
        let list: Vec<&Account> = accounts.iter().filter(|a| a.game == g).collect();
        let Some(acc) = settings.last_account.get(g).and_then(|id| list.iter().find(|a| a.id == *id)).or(list.first()) else {
            continue;
        };
        let item = |run: bool, reason: &str| AutoItem { game: g.into(), account_id: acc.id, run, reason: reason.into() };
        let can_sync = games::game_of(g).map(|v| v.can_sync).unwrap_or(false);
        let opt_in = games::game_of(g).map(|v| v.auto == AutoMode::AfterFirstManual).unwrap_or(false);
        out.push(if settings.auto_sync_off.iter().any(|x| x == g) {
            item(false, "已在設定關閉這款的自動更新")
        } else if !can_sync {
            item(false, "不支援直接更新")
        } else if opt_in && acc.last_sync.trim().is_empty() {
            item(false, "還沒自己更新過一次")
        } else if (g == GAME_ENDFIELD || g == GAME_ARKNIGHTS || g == GAME_ARKNIGHTS_YOSTAR) && !acc.has_token {
            item(false, "沒有保存登入，要重新加入帳號")
        } else if parse_local(&acc.last_sync).map(|t| (now - t).num_seconds() < MIN_GAP_SECS && (now - t).num_seconds() >= 0).unwrap_or(false) {
            item(false, "1 小時內更新過")
        } else {
            item(true, "")
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acc(id: i64, game: &str, token: bool, last: &str) -> Account {
        Account { id, game: game.into(), has_token: token, last_sync: last.into(), ..Default::default() }
    }
    fn t(s: &str) -> NaiveDateTime {
        parse_local(s).unwrap()
    }

    #[test]
    fn plans_only_eligible_accounts() {
        let s = Settings::default();
        assert!(s.auto_sync, "預設開");
        let now = t("2026-12-22 12:00:00");
        // 沒有帳號：不連線
        assert!(plan(&s, &[], now).is_empty());
        let accs = [
            acc(1, "endfield", true, "2026-12-22 10:00:00"),
            acc(2, "zzz", false, "2026-12-22 11:30:00"),
            acc(3, "hsr", false, ""),
            acc(4, "silverpalace", false, ""),
        ];
        let p = plan(&s, &accs, now);
        assert_eq!(p.iter().map(|i| (i.game.as_str(), i.run)).collect::<Vec<_>>(), vec![("endfield", true), ("zzz", false), ("hsr", true)]);
        assert_eq!(p[1].reason, "1 小時內更新過");
        // 終末地沒有保存登入
        let p = plan(&s, &[acc(1, "endfield", false, "")], now);
        assert!(!p[0].run && p[0].reason.contains("重新加入"));
        // 時鐘倒退（上次時間在未來）不算「1 小時內」
        assert!(plan(&s, &[acc(1, "endfield", true, "2026-12-23 10:00:00")], now)[0].run);
    }

    #[test]
    fn new_games_wait_for_first_manual_update() {
        let s = Settings::default();
        let now = t("2026-12-22 12:00:00");
        let accs = [acc(1, "genshin", false, ""), acc(2, "wuwa", false, "2026-12-22 08:00:00"), acc(3, "arknights", false, "2026-12-22 08:00:00"), acc(4, "nte", false, "")];
        let p = plan(&s, &accs, now);
        assert_eq!(p.iter().map(|i| (i.game.as_str(), i.run)).collect::<Vec<_>>(), vec![("genshin", false), ("wuwa", true), ("arknights", false)]);
        assert_eq!(p[0].reason, "還沒自己更新過一次");
        assert!(p[2].reason.contains("重新加入"), "明日方舟要有保存的登入");
        // 可逐款關閉
        let s2 = Settings { auto_sync_off: vec!["wuwa".into()], ..Default::default() };
        assert!(!plan(&s2, &accs, now)[1].run);
    }

    #[test]
    fn respects_switches_and_selected_account() {
        let now = t("2026-12-22 12:00:00");
        let accs = [acc(1, "endfield", true, ""), acc(5, "endfield", true, ""), acc(2, "hsr", false, "")];
        let mut s = Settings::default();
        s.last_account.insert("endfield".into(), 5);
        let p = plan(&s, &accs, now);
        assert_eq!(p[0].account_id, 5, "用總覽上代表的帳號");
        s.auto_sync_off = vec!["hsr".into()];
        let p = plan(&s, &accs, now);
        assert!(p[0].run && !p[1].run && p[1].reason.contains("關閉"));
        s.auto_sync = false;
        assert!(plan(&s, &accs, now).is_empty());
    }

    /// 產生「開啟時自動更新」端對端測試用的資料夾（不是一般測試；手動執行）：
    ///   LL_FIXTURE_DIR=<資料夾> cargo test make_autosync_fixture -- --ignored
    /// 內容：終末地帳號（假帳號 token，經模擬伺服器加入）、星穹鐵道與絕區零帳號（各卡池一筆種子紀錄、合成的遊戲快取）。
    /// 之後以 --data-dir <資料夾> --mock-base http://127.0.0.1:<埠> 啟動，所有請求都送到模擬伺服器。
    #[test]
    #[ignore]
    fn make_autosync_fixture() {
        use crate::db::{ImportResult, Store};
        use crate::record::ImportRow;
        use serde_json::json;
        let Some(dir) = std::env::var_os("LL_FIXTURE_DIR").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let s = Store::open(&dir.join("luck_ledger.db")).unwrap();
        let srv = crate::http::testserver::start(|r| {
            let ok = |d: serde_json::Value| (200, vec![], json!({"status": 0, "code": 0, "data": d}).to_string());
            if r.path.starts_with("/user/oauth2/v2/grant") {
                return ok(json!({"token": "OAUTH"}));
            }
            if r.path.starts_with("/account/binding/v1/binding_list") {
                return ok(json!({"list": [{"appCode": "endfield", "bindingList": [{"uid": 777, "roles": [{"roleId": "R1", "serverId": "2", "nickName": "測試員", "serverName": "亞服"}]}]}]}));
            }
            (404, vec![], "{}".into())
        });
        let b = srv.base.clone();
        let ep = crate::endfield::Endpoints { gacha: b.clone(), as_: b.clone(), binding: b.clone(), u8: b };
        crate::endfield::login(&s, "gryphline", r#"{"data":{"content":"FAKE-ACCOUNT-TOKEN"}}"#, &ep, &|| false).unwrap();
        for (game, uid, data, host, biz, region, init) in [
            ("hsr", "800", "StarRail_Data", "public-operation-hkrpg-sg.hoyoverse.com", "hkrpg_global", "prod_official_asia", "default_gacha_type=11"),
            ("zzz", "900", "ZenlessZoneZero_Data", "public-operation-nap-sg.hoyoverse.com", "nap_global", "prod_gf_jp", "init_log_gacha_base_type=2"),
        ] {
            let rows: Vec<ImportRow> = crate::hoyo::hoyo_types(game)
                .into_iter()
                .map(|nt| ImportRow { game: game.into(), uid: uid.into(), native_type: nt.into(), record_id: format!("{}", 1000 + nt.parse::<i64>().unwrap_or(0)), name: "種子".into(), rank: 3, count: 1, time_raw: "2026-01-01 10:00:00".into(), ..Default::default() })
                .collect();
            s.import_rows(&rows, "fixture", &mut ImportResult::default()).unwrap();
            let cache = dir.join("mock-games").join(data).join("webCaches").join("2.3.0.0").join("Cache").join("Cache_Data");
            let url = format!("1/0/https://{host}/common/gacha_record/index.html?authkey_ver=1&sign_type=2&auth_appid=webview_gacha&authkey=FAKE%2Bkey%3D&game_biz={biz}&region={region}&lang=zh-tw&{init}");
            crate::diskcache::tests::synth_cache(&cache, &[(url.as_str(), (11_644_473_600u64 + 1_790_000_000) * 1_000_000)]);
            let acc = s.accounts().unwrap().into_iter().find(|a| a.game == game).unwrap();
            s.set_account_extra(acc.id, "dataFolder", &cache.to_string_lossy()).unwrap();
        }
        assert_eq!(s.accounts().unwrap().len(), 3);
    }
}
