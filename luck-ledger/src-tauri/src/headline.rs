//! 綜合評價要看哪個卡池：總覽與統計頁共用同一套挑選規則。
//!
//! 規則：優先看主要的限定角色池（終末地特許尋訪、絕區零獨家頻段、星穹鐵道角色活動躍遷、白銀之城限時劇目）；
//! 該池樣本不足（或沒有紀錄）時，才照卡池的顯示順序改用下一個有評價的池。
//! 這裡只決定「看哪一個池」，各池本身的統計與評價完全沿用 stats／rating 的結果。
//!
//! 與 Go 版刻意不同：Go 版的網頁是取「完整間隔樣本數最多」的池（見 `go_pick`），
//! 所以光錐池抽得多時會顯示光錐池的評價，和總覽對不上。

use crate::games::{GAME_ENDFIELD, GAME_HSR, GAME_SILVER, GAME_ZZZ};
use crate::rating::Grade;
use crate::stats::PoolStats;
use serde::Serialize;

/// 各遊戲的主要限定角色池（卡池類型的原始代號）。
pub fn primary_pool(game: &str) -> Option<&'static str> {
    Some(match game {
        GAME_ENDFIELD => "E_CharacterGachaPoolType_Special",
        GAME_ZZZ => "2",
        GAME_HSR => "11",
        GAME_SILVER => "limited",
        _ => return None,
    })
}

/// 這個池有沒有可用的評價（樣本足夠、有等級）。
pub fn rated(p: &PoolStats) -> bool {
    p.rating.as_ref().is_some_and(|r| !r.insufficient && r.grade.is_some())
}

/// 綜合評價用的卡池。stats 要是同一個帳號、照顯示順序排好的卡池（full_stats 的輸出）。
pub fn pick(stats: &[PoolStats]) -> Option<&PoolStats> {
    let primary = stats.first().and_then(|p| primary_pool(&p.game));
    stats.iter().find(|p| Some(p.pool_type.as_str()) == primary && rated(p)).or_else(|| stats.iter().find(|p| rated(p)))
}

/// Go 版網頁的挑法：有等級的池裡完整間隔樣本數最多的那個（同數時取排在前面的）。
/// 只用來在測試與比對輸出裡標明刻意不同之處，畫面不使用。
pub fn go_pick(stats: &[PoolStats]) -> Option<&PoolStats> {
    let mut best: Option<&PoolStats> = None;
    for p in stats.iter().filter(|p| p.rating.as_ref().is_some_and(|r| r.grade.is_some())) {
        let n = |x: &PoolStats| x.rating.as_ref().map(|r| r.samples).unwrap_or(0);
        if best.is_none_or(|b| n(p) > n(b)) {
            best = Some(p);
        }
    }
    best
}

/// 綜合評價（總覽卡片與統計頁上方顯示的那一個）。
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Headline {
    pub pool_type: String,
    /// 評價取自哪個卡池（畫面上要標出來）
    pub pool_name: String,
    pub grade: Grade,
    pub luck: f64,
    /// 是不是主要的限定角色池；false 表示該池樣本不足而改看別的池
    pub primary: bool,
}

pub fn headline(stats: &[PoolStats]) -> Option<Headline> {
    let p = pick(stats)?;
    let r = p.rating.as_ref()?;
    Some(Headline {
        pool_type: p.pool_type.clone(),
        pool_name: p.name.clone(),
        grade: r.grade.clone()?,
        luck: r.luck,
        primary: primary_pool(&p.game) == Some(p.pool_type.as_str()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games;
    use crate::rating::{grade_of, Rating};
    use crate::stats::tests::pool_for_test;

    /// 造一個有（或沒有）評價的卡池：samples 是完整間隔數，少於 3 視為樣本不足。
    fn pool(game: &str, pool_type: &str, samples: usize, luck: f64) -> PoolStats {
        let insufficient = samples < crate::rating::MIN_SAMPLES;
        let rating = Rating { samples, luck, insufficient, grade: (!insufficient).then(|| grade_of(luck)), ..Default::default() };
        pool_for_test(game, pool_type, Some(rating))
    }

    #[test]
    fn primary_pools_are_the_limited_character_pools() {
        for (game, name) in [(GAME_ENDFIELD, "特許尋訪"), (GAME_ZZZ, "獨家頻段"), (GAME_HSR, "角色活動躍遷"), (GAME_SILVER, "限時劇目")] {
            let native = primary_pool(game).unwrap();
            let cat = games::game_of(game).unwrap().category(native).unwrap();
            assert_eq!(cat.name, name);
            assert_eq!(cat.order, 0, "主要限定角色池也要是顯示順序的第一個");
            assert_ne!(cat.category, "weapon");
        }
        assert_eq!(primary_pool("unknown"), None);
    }

    #[test]
    fn prefers_primary_pool_even_when_another_has_more_samples() {
        // 星穹鐵道：角色池 55 次、光錐池 58 次。主人看到的矛盾就是這個情況。
        let stats = vec![pool(GAME_HSR, "11", 55, 60.0), pool(GAME_HSR, "12", 58, 27.0), pool(GAME_HSR, "1", 12, 50.0)];
        let h = headline(&stats).unwrap();
        assert_eq!((h.pool_type.as_str(), h.pool_name.as_str(), h.primary), ("11", "角色活動躍遷", true));
        assert_eq!((h.luck, h.grade.clone()), (60.0, grade_of(60.0)));
        // 刻意與 Go 版不同：Go 版取樣本數最多的池（這裡是光錐池）
        assert_eq!(go_pick(&stats).unwrap().pool_type, "12");
        assert_ne!(go_pick(&stats).unwrap().pool_type, pick(&stats).unwrap().pool_type);
    }

    #[test]
    fn falls_back_in_display_order_when_primary_is_insufficient() {
        // 主要池樣本不足 → 照顯示順序用下一個有評價的池（不是樣本最多的）
        let stats = vec![pool(GAME_ZZZ, "2", 2, 90.0), pool(GAME_ZZZ, "3", 5, 30.0), pool(GAME_ZZZ, "1", 40, 70.0)];
        let h = headline(&stats).unwrap();
        assert_eq!((h.pool_type.as_str(), h.pool_name.as_str(), h.primary, h.luck), ("3", "音擎頻段", false, 30.0));
        assert_eq!(go_pick(&stats).unwrap().pool_type, "1");
        // 主要池沒有紀錄（不在清單裡）也一樣
        let stats = vec![pool(GAME_ENDFIELD, "E_CharacterGachaPoolType_Standard", 1, 50.0), pool(GAME_ENDFIELD, "weapon_special", 4, 47.0)];
        assert_eq!(headline(&stats).unwrap().pool_name, "限定申領");
        // 沒有評價模型的池跳過
        let stats = vec![pool_for_test(GAME_SILVER, "limited", None), pool(GAME_SILVER, "standard", 3, 82.0)];
        assert_eq!(headline(&stats).unwrap().pool_name, "固定劇目");
    }

    #[test]
    fn none_when_nothing_is_rated() {
        assert_eq!(headline(&[]), None);
        assert_eq!(headline(&[pool(GAME_HSR, "11", 2, 60.0), pool(GAME_HSR, "12", 0, 0.0)]), None);
        assert!(go_pick(&[pool(GAME_HSR, "11", 2, 60.0)]).is_none());
    }

    #[test]
    fn all_four_games_use_their_primary_pool() {
        for (game, primary, other) in [(GAME_ENDFIELD, "E_CharacterGachaPoolType_Special", "weapon_special"), (GAME_ZZZ, "2", "3"), (GAME_HSR, "11", "12"), (GAME_SILVER, "limited", "standard")] {
            let stats = vec![pool(game, primary, 3, 40.0), pool(game, other, 99, 99.0)];
            assert_eq!(pick(&stats).unwrap().pool_type, primary, "{game}");
        }
    }
}
