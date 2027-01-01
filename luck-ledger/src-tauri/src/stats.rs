//! 統計（與 Go 版 stats.go 行為一致）：
//!   - 贈禮紀錄不計入
//!   - 免費抽不計入保底；免費抽出的金也不重置保底
//!   - 保底依 native_type 共享，上限由遊戲登記表決定
//!   - 只看 tier（3 金、2 紫、1 藍）

use crate::games::{self, category_order, kind_of, pity_max_for, pool_type_name};
use crate::players::PlayerAvg;
use crate::rating::Rating;
use crate::record::Record;
use crate::up;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct SixStar {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub item_id: String,
    pub pity: i32,
    pub is_free: bool,
    pub is_new: bool,
    pub pool_name: String,
    pub gacha_ts: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub up: Option<bool>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct BannerCount {
    pub pool_id: String,
    pub pool_name: String,
    pub pulls: i32,
    pub six: i32,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct PoolStats {
    pub kind: String,
    pub pool_type: String,
    pub name: String,
    pub total: i32,
    pub paid: i32,
    pub free: i32,
    pub six: i32,
    pub five: i32,
    pub four: i32,
    pub pity: i32,
    pub pity_max: i32,
    #[serde(skip_serializing_if = "is_zero")]
    pub featured_limit: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since_featured: Option<i32>,
    pub avg_six: f64,
    pub six_list: Vec<SixStar>,
    pub banners: Vec<BannerCount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<Rating>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub players: Vec<PlayerAvg>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub players_note: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub players_note_url: String,

    #[serde(skip_serializing_if = "is_false")]
    pub has_up: bool,
    #[serde(skip_serializing_if = "is_zero")]
    pub up_count: i32,
    #[serde(skip_serializing_if = "is_zero_f")]
    pub up_avg: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub up_win_count: i32,
    #[serde(skip_serializing_if = "is_zero_f")]
    pub up_win_rate: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub up_trials: i32,
    #[serde(skip_serializing_if = "is_zero")]
    pub up_unknown: i32,

    #[serde(skip)]
    pub game: String,
    #[serde(skip)]
    since_up: i32,
    #[serde(skip)]
    up_spent: i32,
    #[serde(skip)]
    prev_gold_up: bool,
    #[serde(skip)]
    banner_up: HashMap<String, bool>,
}

fn is_zero(v: &i32) -> bool {
    *v == 0
}
fn is_zero_f(v: &f64) -> bool {
    *v == 0.0
}
fn is_false(v: &bool) -> bool {
    !*v
}

pub fn round2(x: f64) -> f64 {
    // Go 的 math.Round：遠離零的四捨五入
    (x * 100.0).round() / 100.0
}

/// 輸入需依時間由舊到新排序。
pub fn compute_stats(recs: &[Record]) -> Vec<PoolStats> {
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut banner_idx: Vec<HashMap<String, usize>> = Vec::new();
    let mut out: Vec<PoolStats> = Vec::new();

    for r in recs {
        if r.gift {
            continue;
        }
        let key = format!("{}|{}", r.game, r.pool_type);
        let gi = match by_key.get(&key) {
            Some(i) => *i,
            None => {
                let mut ps = PoolStats {
                    kind: kind_of(&r.category).into(),
                    pool_type: r.pool_type.clone(),
                    name: pool_type_name(&r.game, &r.pool_type),
                    pity_max: pity_max_for(&r.game, &r.pool_type),
                    game: r.game.clone(),
                    ..Default::default()
                };
                if let Some(g) = games::game_of(&r.game) {
                    ps.featured_limit = g.featured_limit(&r.pool_type);
                }
                if let Some(u) = up::resolve(&r.game, &Record { game: r.game.clone(), pool_type: r.pool_type.clone(), ..Default::default() }) {
                    ps.has_up = u.info.has_up;
                }
                out.push(ps);
                banner_idx.push(HashMap::new());
                by_key.insert(key, out.len() - 1);
                out.len() - 1
            }
        };
        let game = games::game_of(&r.game);
        let up_independent = game.map(|g| g.up_independent).unwrap_or(false);
        let ps = &mut out[gi];
        ps.total += 1;
        // 從有明確標示的限定五星起算；未知五星打斷可判讀區間。
        if ps.featured_limit > 0 {
            if let Some(v) = ps.since_featured.as_mut() {
                *v += 1;
            }
            if r.tier == 3 {
                match r.item_type.as_str() {
                    "f" => ps.since_featured = Some(0),
                    "o" => {}
                    _ => ps.since_featured = None,
                }
            }
        }
        if r.is_free {
            ps.free += 1;
        } else {
            ps.paid += 1;
            ps.pity += 1;
            ps.since_up += 1;
        }

        let bi = match banner_idx[gi].get(&r.pool_id) {
            Some(i) => *i,
            None => {
                ps.banners.push(BannerCount { pool_id: r.pool_id.clone(), pool_name: r.pool_name.clone(), ..Default::default() });
                banner_idx[gi].insert(r.pool_id.clone(), ps.banners.len() - 1);
                ps.banners.len() - 1
            }
        };
        ps.banners[bi].pulls += 1;

        match r.tier {
            3 => {
                ps.six += 1;
                ps.banners[bi].six += 1;
                let mut six = SixStar {
                    name: r.item_name.clone(),
                    item_id: r.item_id.clone(),
                    pity: ps.pity,
                    is_free: r.is_free,
                    is_new: r.is_new,
                    pool_name: r.pool_name.clone(),
                    gacha_ts: r.gacha_ts.clone(),
                    up: None,
                    version: String::new(),
                };
                if let Some(res) = up::resolve(&r.game, r) {
                    let info = res.info;
                    let mut is_up = false;
                    if info.known {
                        six.up = Some(info.up);
                        six.version = res.version.clone();
                        is_up = info.up;
                    } else if ps.has_up {
                        ps.up_unknown += 1;
                    }
                    if is_up {
                        ps.up_count += 1;
                        ps.up_spent += ps.since_up;
                        ps.since_up = 0;
                    }
                    if up_independent {
                        // 每個付費金都是獨立的 50/50；單一卡池 120 抽保證的 UP 不算。
                        if info.known {
                            let already = *ps.banner_up.get(&r.pool_id).unwrap_or(&false);
                            let forced = is_up && up::endfield_forced_up(&r.pool_type) && ps.banners[bi].pulls >= 120 && !already;
                            if !r.is_free && !forced {
                                ps.up_trials += 1;
                                if is_up {
                                    ps.up_win_count += 1;
                                }
                            }
                            if is_up {
                                ps.banner_up.insert(r.pool_id.clone(), true);
                            }
                        }
                    } else if is_up && (ps.six_list.is_empty() || ps.prev_gold_up) {
                        ps.up_win_count += 1;
                    }
                    ps.prev_gold_up = is_up;
                }
                ps.six_list.push(six);
                if !r.is_free {
                    ps.pity = 0;
                }
            }
            2 => ps.five += 1,
            1 => ps.four += 1,
            _ => {}
        }
    }

    for ps in out.iter_mut() {
        let paid_six = ps.six_list.iter().filter(|s| !s.is_free).count() as i32;
        if paid_six > 0 {
            ps.avg_six = (ps.paid - ps.pity) as f64 / paid_six as f64;
        }
        if ps.has_up {
            if ps.up_count > 0 {
                ps.up_avg = round2(ps.up_spent as f64 / ps.up_count as f64);
            }
            let independent = games::game_of(&ps.game).map(|g| g.up_independent).unwrap_or(false);
            if independent {
                if ps.up_trials > 0 {
                    ps.up_win_rate = round2(ps.up_win_count as f64 / ps.up_trials as f64 * 100.0);
                }
            } else {
                let d = ps.six - ps.up_count + ps.up_win_count;
                if d > 0 {
                    ps.up_win_rate = round2(ps.up_win_count as f64 / d as f64 * 100.0);
                }
            }
        }
    }
    // 依登記表的顯示順序；順序相同時角色在前（穩定排序）
    out.sort_by(|a, b| {
        let (oa, ob) = (category_order(&a.game, &a.pool_type), category_order(&b.game, &b.pool_type));
        if oa != ob {
            return oa.cmp(&ob);
        }
        let ac = a.kind == "char" && b.kind != "char";
        let bc = b.kind == "char" && a.kind != "char";
        if ac {
            std::cmp::Ordering::Less
        } else if bc {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    out
}

/// 完整統計：計算、評價、玩家平均。
pub fn full_stats(recs: &[Record]) -> Vec<PoolStats> {
    full_stats_at(recs, chrono::Utc::now().timestamp_millis())
}

/// 帳號的完整統計：帶入資料庫裡的白銀之城起點記號。
pub fn account_full_stats(store: &crate::db::Store, account_id: i64, recs: &[Record]) -> Result<Vec<PoolStats>, String> {
    let starts = store.silver_starts(account_id)?;
    Ok(full_stats_with(recs, chrono::Utc::now().timestamp_millis(), &starts))
}

/// 同 full_stats，但指定「現在」（白銀之城判斷最早的紀錄有沒有超過官方可查期限時用；測試用固定值）。
pub fn full_stats_at(recs: &[Record], now_ms: i64) -> Vec<PoolStats> {
    full_stats_with(recs, now_ms, &HashMap::new())
}

/// 同 full_stats_at，另外傳入白銀之城的起點記號（Store::silver_starts）。
pub fn full_stats_with(recs: &[Record], now_ms: i64, starts: &crate::db::SilverStarts) -> Vec<PoolStats> {
    // 白銀之城沒標示限定與否的五星先依官方規則判斷；計數、圓餅圖、評價都用同一份結果。
    let recs = crate::silver_kind::infer(recs);
    let mut stats = compute_stats(&recs);
    crate::rating::attach_ratings(&mut stats, &crate::rating::silver_observations_with(&recs, now_ms, starts));
    crate::players::attach_players(&mut stats);
    stats
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::games::GAME_ENDFIELD;

    /// 測試用：造一個只有遊戲、卡池與評價的 PoolStats（其他模組看不到私有欄位，所以放在這裡）。
    pub fn pool_for_test(game: &str, pool_type: &str, rating: Option<Rating>) -> PoolStats {
        PoolStats { game: game.into(), pool_type: pool_type.into(), name: games::pool_type_name(game, pool_type), rating, ..Default::default() }
    }

    fn ef(pt: &str, rarity: i32, free: bool, pool: &str, item: &str) -> Record {
        Record {
            game: GAME_ENDFIELD.into(),
            category: games::endfield_category_of("char", pt),
            tier: games::endfield_tier_of(rarity),
            kind: "char".into(),
            pool_type: pt.into(),
            pool_id: pool.into(),
            item_id: item.into(),
            item_name: item.into(),
            rarity,
            is_free: free,
            ..Default::default()
        }
    }

    #[test]
    fn pity_free_and_gift() {
        let sp = "E_CharacterGachaPoolType_Special";
        let mut v = vec![];
        for _ in 0..9 {
            v.push(ef(sp, 4, false, "special_1_0_1", "x"));
        }
        v.push(ef(sp, 6, false, "special_1_0_1", "chr_0016_laevat"));
        v.push(ef(sp, 4, true, "special_1_0_1", "x"));
        v.push(ef(sp, 6, true, "special_1_0_1", "y"));
        let mut g = ef(sp, 6, false, "special_1_0_1", "y");
        g.gift = true;
        v.push(g);
        v.push(ef(sp, 5, false, "special_1_0_1", "z"));
        let s = compute_stats(&v);
        assert_eq!(s.len(), 1);
        let p = &s[0];
        assert_eq!(p.total, 13); // 贈禮不計，其餘 13 抽
        assert_eq!(p.free, 2);
        assert_eq!(p.six, 2);
        assert_eq!(p.pity, 1);
        assert_eq!(p.six_list[0].pity, 10);
        assert_eq!(p.avg_six, 10.0);
        assert!(p.has_up);
        assert_eq!(p.up_trials, 1);
        assert_eq!(p.up_win_count, 1);
        assert_eq!(p.up_win_rate, 100.0);
    }
}
