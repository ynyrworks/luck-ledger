//! 遊戲登記表：每款遊戲的卡池類別、星級對應與保底上限都登記在這裡。
//! 統計（stats.rs）只看 tier 與這張表；行為與 Go 版 games.go 一致。
//!
//! 通用 tier：3 = 金、2 = 紫、1 = 藍。

use serde::Serialize;

pub const GAME_ENDFIELD: &str = "endfield";
pub const GAME_ZZZ: &str = "zzz";
pub const GAME_HSR: &str = "hsr";
pub const GAME_SILVER: &str = "silverpalace";

/// 介面上的遊戲順序。
pub const GAME_ORDER: [&str; 4] = [GAME_ENDFIELD, GAME_ZZZ, GAME_HSR, GAME_SILVER];

#[derive(Clone, Copy, Debug)]
pub struct CategoryInfo {
    pub native: &'static str,
    /// 通用類別：special / standard / weapon …（寫入 records.category）
    pub category: &'static str,
    pub name: &'static str,
    pub order: i32,
    /// 金保底上限（0 表示沒有固定保底）
    pub pity_max: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct TierInfo {
    pub rank: i32,
    pub tier: i32,
    pub label: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpKind {
    None,
    /// 終末地：內嵌卡池表
    Endfield,
    /// HoYo.Gacha 名單：Business 1 星鐵、2 絕區零
    Hoyo(i32),
}

pub struct Game {
    pub id: &'static str,
    pub name: &'static str,
    pub short: &'static str,
    pub categories: &'static [CategoryInfo],
    pub tiers: &'static [TierInfo],
    pub source: &'static str,
    pub can_sync: bool,
    pub up: UpKind,
    /// 每個金都是獨立 50/50（終末地）
    pub up_independent: bool,
    pub default_pity: i32,
    /// 限定五星保底（與任意五星的出貨間隔分開計算）
    pub featured_limits: &'static [(&'static str, i32)],
    /// 終末地：不認得的類型依前綴推保底
    pub weapon_prefix_fallback: bool,
}

const fn cat(native: &'static str, category: &'static str, name: &'static str, order: i32, pity_max: i32) -> CategoryInfo {
    CategoryInfo { native, category, name, order, pity_max }
}
const fn tier(rank: i32, tier: i32, label: &'static str) -> TierInfo {
    TierInfo { rank, tier, label }
}

static SILVER: Game = Game {
    id: GAME_SILVER,
    name: "白銀之城",
    short: "白銀之城",
    source: "silver-import",
    can_sync: false,
    tiers: &[tier(5, 3, "5★"), tier(4, 2, "4★"), tier(3, 1, "3★"), tier(0, 0, "3★ 或 4★")],
    categories: &[
        cat("limited", "special", "限時劇目", 0, 0),
        cat("motive", "weapon", "限時獨白", 1, 0),
        // 官方公告 id=375：80 抽內必得五星
        cat("standard", "standard", "固定劇目", 2, 80),
        cat("smotive", "weapon", "固定獨白", 3, 80),
        cat("debut", "beginner", "首演", 4, 0),
    ],
    up: UpKind::None,
    up_independent: false,
    default_pity: 0,
    featured_limits: &[("limited", 100), ("motive", 80)],
    weapon_prefix_fallback: false,
};

static ENDFIELD: Game = Game {
    id: GAME_ENDFIELD,
    name: "明日方舟：終末地",
    short: "終末地",
    source: "endfield-account",
    can_sync: true,
    tiers: &[tier(6, 3, "6★"), tier(5, 2, "5★"), tier(4, 1, "4★")],
    categories: &[
        cat("E_CharacterGachaPoolType_Special", "special", "特許尋訪", 0, 80),
        cat("E_CharacterGachaPoolType_Rerun", "rerun", "重構尋訪", 1, 80),
        cat("E_CharacterGachaPoolType_Joint", "joint", "輝光慶典", 2, 80),
        cat("E_CharacterGachaPoolType_Standard", "standard", "基礎尋訪", 3, 80),
        // 啟程池 40 抽：來源是 GameWith 等攻略；主人已決定用 40。
        cat("E_CharacterGachaPoolType_Beginner", "beginner", "啟程尋訪", 4, 40),
        cat("weapon_special", "weapon", "限定申領", 5, 40),
        cat("weapon_rerun", "weapon", "重構申領", 6, 40),
        cat("weapon_constant", "weapon", "常駐申領", 7, 40),
    ],
    up: UpKind::Endfield,
    up_independent: true,
    default_pity: 80,
    featured_limits: &[],
    weapon_prefix_fallback: true,
};

static ZZZ: Game = Game {
    id: GAME_ZZZ,
    name: "絕區零",
    short: "絕區零",
    source: "hoyo-native",
    can_sync: true,
    tiers: &[tier(4, 3, "S"), tier(3, 2, "A"), tier(2, 1, "B")],
    categories: &[
        cat("2", "special", "獨家頻段", 0, 90),
        cat("3", "weapon", "音擎頻段", 1, 80),
        cat("1", "standard", "常駐頻段", 2, 90),
        cat("5", "bangboo", "邦布頻段", 3, 80),
    ],
    up: UpKind::Hoyo(2),
    up_independent: false,
    default_pity: 90,
    featured_limits: &[],
    weapon_prefix_fallback: false,
};

static HSR: Game = Game {
    id: GAME_HSR,
    name: "崩壞：星穹鐵道",
    short: "星穹鐵道",
    source: "hoyo-native",
    can_sync: true,
    tiers: &[tier(5, 3, "5★"), tier(4, 2, "4★"), tier(3, 1, "3★")],
    categories: &[
        cat("11", "special", "角色活動躍遷", 0, 90),
        cat("12", "weapon", "光錐活動躍遷", 1, 80),
        cat("21", "special_collab", "聯動角色活動躍遷", 2, 90),
        cat("22", "weapon", "聯動光錐活動躍遷", 3, 80),
        cat("1", "standard", "群星躍遷", 4, 90),
    ],
    up: UpKind::Hoyo(1),
    up_independent: false,
    default_pity: 90,
    featured_limits: &[],
    weapon_prefix_fallback: false,
};

/// 以 accounts.game 查登記項；空字串視為終末地（舊資料）。
pub fn game_of(id: &str) -> Option<&'static Game> {
    match id {
        "" | GAME_ENDFIELD => Some(&ENDFIELD),
        GAME_ZZZ => Some(&ZZZ),
        GAME_HSR => Some(&HSR),
        GAME_SILVER => Some(&SILVER),
        _ => None,
    }
}

pub fn all_games() -> impl Iterator<Item = &'static Game> {
    GAME_ORDER.iter().filter_map(|id| game_of(id))
}

impl Game {
    pub fn category(&self, native: &str) -> Option<&'static CategoryInfo> {
        self.categories.iter().find(|c| c.native == native)
    }
    pub fn tier_of_rank(&self, rank: i32) -> i32 {
        self.tiers.iter().find(|t| t.rank == rank).map(|t| t.tier).unwrap_or(0)
    }
    pub fn tier_label(&self, tier: i32) -> &'static str {
        self.tiers.iter().find(|t| t.tier == tier).map(|t| t.label).unwrap_or("")
    }
    pub fn featured_limit(&self, native: &str) -> i32 {
        self.featured_limits.iter().find(|(k, _)| *k == native).map(|(_, v)| *v).unwrap_or(0)
    }
}

pub fn pool_type_name(game: &str, native: &str) -> String {
    match game_of(game).and_then(|g| g.category(native)) {
        Some(c) => c.name.to_string(),
        None => native.to_string(),
    }
}

pub fn pity_max_for(game: &str, native: &str) -> i32 {
    let Some(g) = game_of(game) else { return 80 };
    if let Some(c) = g.category(native) {
        return c.pity_max;
    }
    if g.weapon_prefix_fallback {
        return if native.starts_with("weapon") { 40 } else { 80 };
    }
    g.default_pity
}

pub fn category_order(game: &str, native: &str) -> i32 {
    game_of(game).and_then(|g| g.category(native)).map(|c| c.order).unwrap_or(1 << 20)
}

/// 由 category 推回 kind（char / weapon）。
pub fn kind_of(category: &str) -> &'static str {
    if category == "weapon" {
        "weapon"
    } else {
        "char"
    }
}

/// 終末地：由 kind 與原生類型推出 category。
pub fn endfield_category_of(kind: &str, native: &str) -> String {
    if kind == "weapon" || native.starts_with("weapon_") {
        return "weapon".into();
    }
    match native {
        "E_CharacterGachaPoolType_Special" => "special".into(),
        "E_CharacterGachaPoolType_Rerun" => "rerun".into(),
        "E_CharacterGachaPoolType_Joint" => "joint".into(),
        "E_CharacterGachaPoolType_Standard" => "standard".into(),
        "E_CharacterGachaPoolType_Beginner" => "beginner".into(),
        _ => native.to_string(),
    }
}

/// 終末地星級 → tier。
pub fn endfield_tier_of(rarity: i32) -> i32 {
    match rarity {
        6 => 3,
        5 => 2,
        4 => 1,
        _ => 0,
    }
}

// ── 介面資訊 ──

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CategoryView {
    pub native_type: String,
    pub name: String,
    pub kind: String,
    pub pity_max: i32,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TierView {
    pub tier: i32,
    pub rank: i32,
    pub label: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    pub id: String,
    pub name: String,
    pub short: String,
    pub can_sync: bool,
    pub categories: Vec<CategoryView>,
    pub tiers: Vec<TierView>,
}

pub fn game_views() -> Vec<GameView> {
    all_games()
        .map(|g| {
            let mut cats: Vec<&CategoryInfo> = g.categories.iter().collect();
            cats.sort_by(|a, b| a.order.cmp(&b.order).then(a.native.cmp(b.native)));
            let mut tiers: Vec<TierView> =
                g.tiers.iter().map(|t| TierView { tier: t.tier, rank: t.rank, label: t.label.into() }).collect();
            tiers.sort_by(|a, b| b.tier.cmp(&a.tier));
            GameView {
                id: g.id.into(),
                name: g.name.into(),
                short: g.short.into(),
                can_sync: g.can_sync,
                categories: cats
                    .into_iter()
                    .map(|c| CategoryView {
                        native_type: c.native.into(),
                        name: c.name.into(),
                        kind: kind_of(c.category).into(),
                        pity_max: c.pity_max,
                    })
                    .collect(),
                tiers,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_matches_go() {
        assert_eq!(pity_max_for(GAME_ENDFIELD, "weapon_new"), 40);
        assert_eq!(pity_max_for(GAME_ENDFIELD, "E_Unknown"), 80);
        assert_eq!(pity_max_for(GAME_ZZZ, "9"), 90);
        assert_eq!(pity_max_for(GAME_SILVER, "standard"), 80);
        assert_eq!(game_of(GAME_ZZZ).unwrap().tier_of_rank(4), 3);
        assert_eq!(game_of("").unwrap().id, GAME_ENDFIELD);
        assert_eq!(game_views().len(), 4);
        assert_eq!(category_order(GAME_HSR, "1"), 4);
        assert_eq!(pool_type_name(GAME_HSR, "99"), "99");
    }
}
