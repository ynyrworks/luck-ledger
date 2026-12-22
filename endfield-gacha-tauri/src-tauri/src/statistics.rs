//! 統計分析引擎

use crate::db::Pull;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const PITY_RULES: &[(&str, u32)] = &[
    ("character_special",  80),
    ("character_standard", 80),
    ("character_beginner", 50),
];

fn hard_pity(pool_type: &str) -> u32 {
    PITY_RULES.iter().find(|(p, _)| *p == pool_type).map(|(_, n)| *n).unwrap_or(80)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SixStarRecord {
    pub char_name:    String,
    pub gacha_ts:     String,
    pub pulls_to_get: u32,
    pub pool_name:    String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolStats {
    pub pool_type:           String,
    pub total:               u32,
    pub rarity_count:        HashMap<u8, u32>,
    pub six_star_count:      u32,
    pub avg_pulls_per_6star: Option<f32>,
    pub pity_count:          u32,
    pub hard_pity:           u32,
    pub pity_pct:            f32,
    pub last_6star:          Option<SixStarRecord>,
    pub six_star_history:    Vec<SixStarRecord>,
}

pub fn analyze(pulls: &[Pull], pool_type: Option<&str>) -> PoolStats {
    let filtered: Vec<&Pull> = if let Some(pt) = pool_type {
        pulls.iter().filter(|p| p.pool_type == pt).collect()
    } else {
        pulls.iter().collect()
    };

    let pt = pool_type.unwrap_or("all").to_string();
    if filtered.is_empty() {
        return PoolStats {
            pool_type: pt, total: 0, rarity_count: HashMap::new(),
            six_star_count: 0, avg_pulls_per_6star: None,
            pity_count: 0, hard_pity: hard_pity(pool_type.unwrap_or("")),
            pity_pct: 0.0, last_6star: None, six_star_history: vec![],
        };
    }

    let total = filtered.len() as u32;
    let mut rarity_count: HashMap<u8, u32> = HashMap::new();
    for p in &filtered { *rarity_count.entry(p.rarity).or_insert(0) += 1; }

    let six_star_count = *rarity_count.get(&6).unwrap_or(&0);
    let avg = if six_star_count > 0 { Some(total as f32 / six_star_count as f32) } else { None };

    // 目前墊抽
    let mut pity_count = 0u32;
    for p in filtered.iter().rev() {
        if p.rarity == 6 { break; }
        pity_count += 1;
    }

    // 6★ 出貨歷史
    let mut history = Vec::new();
    let mut since_last = 0u32;
    for p in &filtered {
        since_last += 1;
        if p.rarity == 6 {
            history.push(SixStarRecord {
                char_name:    p.char_name.clone(),
                gacha_ts:     p.gacha_ts.clone(),
                pulls_to_get: since_last,
                pool_name:    p.pool_name.clone(),
            });
            since_last = 0;
        }
    }

    let last_6star = history.last().cloned();
    let hp = hard_pity(pool_type.unwrap_or(""));
    let pity_pct = (pity_count as f32 / hp as f32 * 100.0).min(100.0);

    PoolStats {
        pool_type: pt, total, rarity_count, six_star_count,
        avg_pulls_per_6star: avg, pity_count, hard_pity: hp,
        pity_pct, last_6star, six_star_history: history,
    }
}

pub fn analyze_all(pulls: &[Pull]) -> HashMap<String, PoolStats> {
    let pool_types: std::collections::HashSet<&str> = pulls.iter().map(|p| p.pool_type.as_str()).collect();
    let mut result = HashMap::new();
    for pt in pool_types { result.insert(pt.to_string(), analyze(pulls, Some(pt))); }
    result.insert("all".into(), analyze(pulls, None));
    result
}
