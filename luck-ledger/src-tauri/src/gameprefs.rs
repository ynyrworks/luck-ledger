//! 側欄要顯示哪些遊戲、照什麼順序。存在 games.json（不放進 settings.json：
//! 退回 0.2.2 時舊版會改寫 settings.json，放在另一個檔才不會被洗掉）。
//!
//! 規則：
//! - 預設顯示「有紀錄」或「在電腦上偵測到」的遊戲，再加上使用者自己從「加入遊戲」加的。
//! - 使用者隱藏的一律不顯示（有紀錄也一樣，紀錄不會被刪）。
//! - 從 0.2.2 以前升級的使用者：第一次開啟時把當時的四款記成「已加入」，畫面不會少掉。

use crate::games::{GAME_ORDER, LEGACY_GAMES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GamePrefs {
    /// 使用者排的順序；沒排到的遊戲接在後面（照預設順序）
    pub order: Vec<String>,
    pub hidden: Vec<String>,
    /// 從「加入遊戲」加進來的
    pub added: Vec<String>,
}

pub const FILE: &str = "games.json";

/// 讀取；檔案不存在時，依「是不是從舊版升級」決定初始值並寫回。
/// `upgraded`：資料夾裡已經有 settings.json 或資料庫有帳號（0.2.2 以前就在用）。
pub fn load_or_init(dir: &Path, upgraded: bool) -> GamePrefs {
    let p = dir.join(FILE);
    if let Ok(b) = std::fs::read(&p) {
        if let Ok(v) = serde_json::from_slice::<GamePrefs>(&b) {
            return sanitize(v);
        }
    }
    let init = GamePrefs { added: if upgraded { LEGACY_GAMES.iter().map(|s| s.to_string()).collect() } else { vec![] }, ..Default::default() };
    let _ = crate::shell::save_json(&p, &init);
    init
}

/// 去掉不認得的遊戲與重複。
pub fn sanitize(mut p: GamePrefs) -> GamePrefs {
    let clean = |v: &mut Vec<String>| {
        let mut seen = BTreeSet::new();
        v.retain(|g| GAME_ORDER.contains(&g.as_str()) && seen.insert(g.clone()));
    };
    clean(&mut p.order);
    clean(&mut p.hidden);
    clean(&mut p.added);
    p
}

/// 完整順序：使用者排的在前，其餘照預設順序。
pub fn full_order(p: &GamePrefs) -> Vec<String> {
    let mut out: Vec<String> = p.order.clone();
    for g in GAME_ORDER {
        if !out.iter().any(|x| x == g) {
            out.push(g.to_string());
        }
    }
    out
}

/// 顯示在側欄與總覽的遊戲（照順序）。
pub fn visible(p: &GamePrefs, with_records: &BTreeSet<String>, detected: &BTreeSet<String>) -> Vec<String> {
    full_order(p)
        .into_iter()
        .filter(|g| !p.hidden.contains(g))
        .filter(|g| with_records.contains(g) || detected.contains(g) || p.added.contains(g))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(v: &[&str]) -> BTreeSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn upgrade_keeps_legacy_games_visible() {
        let d = tempfile::tempdir().unwrap();
        let p = load_or_init(d.path(), true);
        assert_eq!(visible(&p, &set(&[]), &set(&[])), vec!["endfield", "zzz", "hsr", "silverpalace"]);
        // 寫回檔案；第二次讀到同一份
        assert_eq!(load_or_init(d.path(), false), p);
    }

    #[test]
    fn fresh_install_shows_records_and_detected_only() {
        let d = tempfile::tempdir().unwrap();
        let p = load_or_init(d.path(), false);
        assert!(visible(&p, &set(&[]), &set(&[])).is_empty());
        assert_eq!(visible(&p, &set(&["wuwa"]), &set(&["genshin", "hsr"])), vec!["hsr", "genshin", "wuwa"]);
    }

    #[test]
    fn hide_order_and_add() {
        let p = sanitize(GamePrefs { order: vec!["wuwa".into(), "bogus".into(), "wuwa".into(), "endfield".into()], hidden: vec!["endfield".into()], added: vec!["nte".into()] });
        assert_eq!(p.order, vec!["wuwa", "endfield"]);
        let v = visible(&p, &set(&["endfield", "wuwa"]), &set(&[]));
        assert_eq!(v, vec!["wuwa", "nte"], "隱藏的就算有紀錄也不顯示；加入的照預設順序接在後面");
        assert_eq!(full_order(&p).len(), GAME_ORDER.len());
    }
}
