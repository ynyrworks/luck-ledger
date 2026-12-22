//! 白銀之城物品對照：官方紀錄沒有物品 ID，名稱語系跟著讀取時的語系走（一鍵讀取目前拿到英文）。
//! 這裡把各語系名稱對到同一個穩定識別（角色 role<N>、獨白 motive-<代號>），
//! 顯示、搜尋、統計、去重都用它，已存在的英文紀錄不用重讀就能顯示繁中名稱與頭像。
//!
//! 來源（2026-12-22 核對）：
//!   - 角色：白銀之城官網角色介紹頁（見 icons::SILVER_ROLES），中英文以同一份角色設定的索引配對。
//!   - 獨白（動機卡）：官網沒有公開清單，只收錄能確認中文名的：
//!     a. 官網繁中與英文新聞（同一則公告的兩個語系版本）同時寫出的名稱；
//!     b. 兩個非官方攻略站（Silver Palace Lab 與 silverpalacecalc）繁中名一致、且英文名對得上的。
//!     只有單一來源的不收錄，畫面上保留原名，不自行翻譯。

use crate::icons::{silver_name_variants, SILVER_ROLES};
use std::collections::HashMap;
use std::sync::OnceLock;

/// (代號, 繁中名, 英文名)
pub const SILVER_MOTIVES: [(&str, &str, &str); 11] = [
    // a. 官網新聞（繁中／英文同一則公告）
    ("burning-stone", "石中流火之謎", "The Burning Stone Mystery"),
    ("office", "辦公室之謎", "The Office Mystery"),
    ("heart-rate", "心跳率之謎", "The Heart Rate Mystery"),
    ("duplicity", "假真心之謎", "The Duplicity Mystery"),
    ("doppelganger", "鏡中你我之謎", "The Doppelganger Mystery"),
    // b. 兩個攻略站一致
    ("daydream", "午間夢之謎", "The Daydream Mystery"),
    ("cinderella-motive", "灰姑娘之謎", "The Cinderella Mystery"),
    ("little-mermaid", "人魚公主之謎", "The Little Mermaid Mystery"),
    ("prosperity", "繁榮之謎", "The Prosperity Mystery"),
    ("curiosity", "好奇心之謎", "The Curiosity Mystery"),
    ("formalism", "形式主義之謎", "The Formalism Mystery"),
];

/// 比對用的寫法：去頭尾空白、連續空白合一、大小寫不分、彎引號當直引號。
fn norm(s: &str) -> String {
    let s: String = s.trim_start_matches('\u{FEFF}').chars().map(|c| if matches!(c, '’' | '‘' | '`') { '\'' } else { c }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// 顯示用的繁中短名：去掉『』，取「・」前的角色名。
fn short_zh(full: &str) -> String {
    let bare: String = full.chars().filter(|c| !"『』「」《》".contains(*c)).collect();
    match bare.find(['・', '·', '‧']).filter(|i| *i > 0) {
        Some(i) => bare[..i].to_string(),
        None => bare,
    }
}

fn table() -> &'static HashMap<String, (String, String)> {
    static T: OnceLock<HashMap<String, (String, String)>> = OnceLock::new();
    T.get_or_init(|| {
        let mut m = HashMap::new();
        for (no, _, zh, en) in SILVER_ROLES {
            let v = (format!("role{no}"), short_zh(zh));
            for n in silver_name_variants(zh).into_iter().chain(silver_name_variants(en)) {
                m.entry(norm(&n)).or_insert_with(|| v.clone());
            }
        }
        for (slug, zh, en) in SILVER_MOTIVES {
            let v = (format!("motive-{slug}"), zh.to_string());
            for n in [zh.to_string(), format!("《{zh}》"), en.to_string()] {
                m.entry(norm(&n)).or_insert_with(|| v.clone());
            }
        }
        m
    })
}

/// 名稱（任一語系）→ (穩定識別, 繁中顯示名)。對照表裡沒有就回傳 None，呼叫端保留原名。
pub fn resolve(name: &str) -> Option<(&'static str, &'static str)> {
    table().get(&norm(name)).map(|(id, zh)| (id.as_str(), zh.as_str()))
}

/// 去重比對用的身分：已知物品用穩定識別，未知的用正規化後的原名。
pub fn identity(item_id: &str, name: &str) -> String {
    match resolve(name) {
        Some((id, _)) => id.to_string(),
        None if !item_id.is_empty() => item_id.to_string(),
        None => format!("name:{}", norm(name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_and_chinese_names_meet() {
        // 官方英文紀錄只寫角色名，不帶括號裡的身分
        assert_eq!(resolve("Gratia"), Some(("role9", "庫拉蒂")));
        assert_eq!(resolve("庫拉蒂・騎士"), Some(("role9", "庫拉蒂")));
        assert_eq!(resolve("庫拉蒂"), Some(("role9", "庫拉蒂")));
        assert_eq!(resolve("Cynthia II"), Some(("role5", "馨西亞二世")));
        assert_eq!(resolve("cynthia  ii "), Some(("role5", "馨西亞二世")));
        assert_eq!(resolve("Cinderella"), Some(("role4", "灰姑娘")));
        assert_eq!(resolve("『灰姑娘』"), Some(("role4", "灰姑娘")));
        assert_eq!(resolve("Tinsley").map(|x| x.1), Some("汀思黎"));
        assert_eq!(resolve("Morgane").map(|x| x.1), Some("摩戈"));
        // 獨白與同名角色分開
        assert_eq!(resolve("The Cinderella Mystery"), Some(("motive-cinderella-motive", "灰姑娘之謎")));
        assert_eq!(resolve("The Burning Stone Mystery"), Some(("motive-burning-stone", "石中流火之謎")));
        assert_eq!(resolve("《石中流火之謎》"), Some(("motive-burning-stone", "石中流火之謎")));
        assert_eq!(resolve("The Duplicity Mystery"), Some(("motive-duplicity", "假真心之謎")));
        // 只有單一來源的不收錄
        assert_eq!(resolve("The Would-Be Adult Mystery"), None);
        // 查不到的不翻譯
        assert_eq!(resolve("The Unknown Thing Mystery"), None);
        assert_eq!(resolve(""), None);
    }

    #[test]
    fn identity_is_language_independent() {
        assert_eq!(identity("", "Gratia"), identity("", "庫拉蒂・騎士"));
        assert_eq!(identity("", "The Daydream Mystery"), identity("", "午間夢之謎"));
        assert_ne!(identity("", "Gratia"), identity("", "Tinsley"));
        assert_eq!(identity("", "Some Card"), identity("", " some  card"));
        assert_ne!(identity("", "Some Card"), identity("", "Other Card"));
    }

    #[test]
    fn table_has_no_collisions() {
        // 每個寫法只能對到一個物品（避免不同物品被當成同一個）
        let mut seen: HashMap<String, String> = HashMap::new();
        for (no, _, zh, en) in SILVER_ROLES {
            for n in silver_name_variants(zh).into_iter().chain(silver_name_variants(en)) {
                let id = format!("role{no}");
                if let Some(prev) = seen.insert(norm(&n), id.clone()) {
                    assert_eq!(prev, id, "「{n}」同時對到兩個物品");
                }
            }
        }
        for (slug, zh, en) in SILVER_MOTIVES {
            for n in [zh, en] {
                let id = format!("motive-{slug}");
                if let Some(prev) = seen.insert(norm(n), id.clone()) {
                    assert_eq!(prev, id, "「{n}」同時對到兩個物品");
                }
            }
        }
    }
}
