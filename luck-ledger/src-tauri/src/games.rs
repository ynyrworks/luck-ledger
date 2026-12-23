//! 遊戲登記表：每款遊戲的卡池類別、星級對應與保底上限都登記在這裡。
//! 統計（stats.rs）只看 tier 與這張表；行為與 Go 版 games.go 一致。
//!
//! 通用 tier：3 = 金、2 = 紫、1 = 藍。

use serde::Serialize;

pub const GAME_ENDFIELD: &str = "endfield";
pub const GAME_ZZZ: &str = "zzz";
pub const GAME_HSR: &str = "hsr";
pub const GAME_SILVER: &str = "silverpalace";
pub const GAME_GENSHIN: &str = "genshin";
pub const GAME_WUWA: &str = "wuwa";
pub const GAME_ARKNIGHTS: &str = "arknights";
pub const GAME_NTE: &str = "nte";
pub const GAME_ARKNIGHTS_YOSTAR: &str = "arknights_yostar";
pub const GAME_PROMILIA: &str = "promilia";

/// 預設的遊戲順序（使用者可在設定裡重新排序）。
pub const GAME_ORDER: [&str; 10] = [
    GAME_ENDFIELD, GAME_ZZZ, GAME_HSR, GAME_SILVER, GAME_GENSHIN, GAME_WUWA, GAME_ARKNIGHTS, GAME_ARKNIGHTS_YOSTAR, GAME_NTE, GAME_PROMILIA,
];

/// 0.2.2 以前就有的遊戲：升級的使用者照舊顯示，畫面不會少掉。
pub const LEGACY_GAMES: [&str; 4] = [GAME_ENDFIELD, GAME_ZZZ, GAME_HSR, GAME_SILVER];

/// 取得紀錄的方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncKind {
    /// 鷹角通行證帳號 token（終末地）
    EndfieldAccount,
    /// 遊戲網頁快取裡的紀錄網址（米哈遊三款）
    HoyoCache,
    /// 遊戲記錄檔裡的紀錄網址，或手動貼網址（鳴潮）
    WuwaLog,
    /// 鷹角通行證帳號 token（明日方舟國服）
    ArknightsAccount,
    /// 一鍵讀取或貼上（白銀之城）
    SilverRead,
    /// 在程式開的官方帳號中心視窗自己登入（明日方舟日／英／韓服）
    YostarLogin,
    /// 只能匯入其他工具的檔案
    ImportOnly,
}

/// 開啟程式時的自動更新。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoMode {
    /// 0.2.2 就有的行為：預設開
    Default,
    /// 使用者自己成功更新過一次之後才自動更新
    AfterFirstManual,
    /// 一律手動
    Never,
}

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
    pub sync: SyncKind,
    pub auto: AutoMode,
    /// 可匯入的檔案格式（uigf、hoyo、nte）
    pub imports: &'static [&'static str],
    /// 官方保留紀錄的期間（介面提醒用；查不到寫空字串）
    pub retention: &'static str,
    /// 角色圖片與繁中名沿用哪一款遊戲的圖鑑（通常是自己）
    pub icons: &'static str,
    /// 紀錄的名稱是其他語系（日、英、韓文）：有圖鑑繁中名時一律用圖鑑的
    pub prefer_catalog_name: bool,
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
    sync: SyncKind::SilverRead,
    auto: AutoMode::Never,
    imports: &[],
    retention: "",
    icons: "",
    prefer_catalog_name: false,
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
    sync: SyncKind::EndfieldAccount,
    auto: AutoMode::Default,
    imports: &[],
    retention: "約 90 天",
    icons: "",
    prefer_catalog_name: false,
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
    sync: SyncKind::HoyoCache,
    auto: AutoMode::Default,
    imports: &["uigf", "hoyo", "csv"],
    retention: "約 6 個月",
    icons: "",
    prefer_catalog_name: false,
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
    sync: SyncKind::HoyoCache,
    auto: AutoMode::Default,
    imports: &["uigf", "hoyo", "csv"],
    retention: "約 6 個月",
    icons: "",
    prefer_catalog_name: false,
};

static GENSHIN: Game = Game {
    id: GAME_GENSHIN,
    name: "原神",
    short: "原神",
    source: "hoyo-native",
    can_sync: true,
    tiers: &[tier(5, 3, "5★"), tier(4, 2, "4★"), tier(3, 1, "3★")],
    // 400（角色活動祈願-2）與 301 共用保底，寫入時併成 301，原本的類型留在 pool_id。
    categories: &[
        cat("301", "special", "角色活動祈願", 0, 90),
        cat("302", "weapon", "武器活動祈願", 1, 80),
        cat("500", "chronicled", "集錄祈願", 2, 90),
        cat("200", "standard", "常駐祈願", 3, 90),
        cat("100", "beginner", "新手祈願", 4, 90),
    ],
    up: UpKind::Hoyo(0),
    up_independent: false,
    default_pity: 90,
    featured_limits: &[],
    weapon_prefix_fallback: false,
    sync: SyncKind::HoyoCache,
    auto: AutoMode::AfterFirstManual,
    imports: &["uigf", "hoyo", "csv"],
    retention: "約 6 個月",
    icons: "",
    prefer_catalog_name: false,
};

static WUWA: Game = Game {
    id: GAME_WUWA,
    name: "鳴潮",
    short: "鳴潮",
    source: "wuwa-log",
    can_sync: true,
    tiers: &[tier(5, 3, "5★"), tier(4, 2, "4★"), tier(3, 1, "3★")],
    // 卡池類型與名稱對照 GoneTone/wuthering-waves-convene-gacha-analyzer（MIT，繁中介面）；沒有 7。
    categories: &[
        cat("1", "special", "角色活動喚取", 0, 80),
        cat("2", "weapon", "武器活動喚取", 1, 80),
        cat("3", "standard", "角色常駐喚取", 2, 80),
        cat("4", "weapon", "武器常駐喚取", 3, 80),
        cat("8", "voyage", "角色新旅喚取", 4, 80),
        cat("9", "weapon", "武器新旅喚取", 5, 80),
        cat("10", "collab", "角色聯動喚取", 6, 80),
        cat("11", "weapon", "武器聯動喚取", 7, 80),
        cat("12", "reverb", "角色憶旅喚取", 8, 80),
        cat("13", "weapon", "武器憶旅喚取", 9, 80),
        cat("5", "beginner", "新手喚取", 10, 50),
        cat("6", "beginner", "新手自選喚取", 11, 80),
    ],
    up: UpKind::None,
    up_independent: false,
    default_pity: 80,
    featured_limits: &[],
    weapon_prefix_fallback: false,
    sync: SyncKind::WuwaLog,
    auto: AutoMode::AfterFirstManual,
    imports: &["csv"],
    retention: "約 6 個月（社群工具說明，未見官方原文）",
    icons: "",
    prefer_catalog_name: false,
};

static ARKNIGHTS: Game = Game {
    id: GAME_ARKNIGHTS,
    name: "明日方舟",
    short: "明日方舟",
    source: "arknights-account",
    can_sync: true,
    // 官方 rarity 0–5 寫入時加 1，存成星數。
    tiers: &[tier(6, 3, "6★"), tier(5, 2, "5★"), tier(4, 1, "4★"), tier(3, 0, "3★")],
    // 官方依「尋訪類別」分頁；限定池每期各自計算保底，這裡按類別合計（見 README）。
    categories: &[
        cat("normal", "standard", "標準尋訪", 0, 99),
        cat("classic", "classic", "中堅尋訪", 1, 99),
        cat("spring_fest", "special", "春節限定尋訪", 2, 99),
        cat("summer_fest", "special", "夏季限定尋訪", 3, 99),
        cat("anniver_fest", "special", "週年限定尋訪", 4, 99),
        cat("linkage", "collab", "聯動尋訪", 5, 99),
    ],
    up: UpKind::None,
    up_independent: false,
    default_pity: 99,
    featured_limits: &[],
    weapon_prefix_fallback: false,
    sync: SyncKind::ArknightsAccount,
    auto: AutoMode::AfterFirstManual,
    imports: &["csv"],
    retention: "",
    icons: "",
    prefer_catalog_name: false,
};

static NTE: Game = Game {
    id: GAME_NTE,
    name: "異環",
    short: "異環",
    source: "nte-import",
    can_sync: false,
    tiers: &[tier(5, 3, "5★"), tier(4, 2, "4★"), tier(3, 1, "3★")],
    // 卡池分類照 NTE_Gacha_Exporter（MIT）的 pool_id 規則；官方沒有公開保底與機率，不顯示保底上限。
    categories: &[
        cat("monopoly_limited", "special", "限定棋盤", 0, 0),
        cat("monopoly_standard", "standard", "標準棋盤", 1, 0),
        cat("fork_lottery", "fork", "弧盤研募", 2, 0),
    ],
    up: UpKind::None,
    up_independent: false,
    default_pity: 0,
    featured_limits: &[],
    weapon_prefix_fallback: false,
    sync: SyncKind::ImportOnly,
    auto: AutoMode::Never,
    imports: &["nte", "csv"],
    retention: "",
    icons: "",
    prefer_catalog_name: false,
};

static ARKNIGHTS_YOSTAR: Game = Game {
    id: GAME_ARKNIGHTS_YOSTAR,
    name: "明日方舟（日・英・韓服）",
    short: "方舟日英韓",
    source: "yostar-account",
    can_sync: true,
    // 官方 rarity 0–5（或「6星」這類文字）寫入時存成星數。
    tiers: &[tier(6, 3, "6★"), tier(5, 2, "5★"), tier(4, 1, "4★"), tier(3, 0, "3★")],
    // 官方紀錄沒有「尋訪類別」，依卡池 ID 前綴分類（分法同 Arknights-Global-Gacha-Analyze 的 classifyPool，MIT，只看行為）。
    // 保底沿用國服已核對的規則；不認得的卡池（含新手、必得類）歸「其他」，不顯示保底、不評價。
    categories: &[
        cat("limited", "special", "限定尋訪", 0, 99),
        cat("linkage", "collab", "聯動尋訪", 1, 99),
        cat("standard", "standard", "標準尋訪", 2, 99),
        cat("classic", "classic", "中堅尋訪", 3, 99),
        cat("other", "other", "其他尋訪", 4, 0),
    ],
    up: UpKind::None,
    up_independent: false,
    default_pity: 0,
    featured_limits: &[],
    weapon_prefix_fallback: false,
    sync: SyncKind::YostarLogin,
    auto: AutoMode::AfterFirstManual,
    imports: &["csv"],
    retention: "約 90 天（英文版公告；日、韓服沒有查到期限）",
    icons: GAME_ARKNIGHTS,
    prefer_catalog_name: true,
};

static PROMILIA: Game = Game {
    id: GAME_PROMILIA,
    name: "藍色星原：旅謠",
    short: "藍色星原",
    source: "apurl-import",
    can_sync: false,
    tiers: &[tier(5, 3, "5★"), tier(4, 2, "4★"), tier(3, 1, "3★")],
    // 卡池分類照 AP-Url（MIT）的五個分類。官方公告只寫弦定觀測 90 抽必得限定五星（TapTap 官方帖「桃笺为契」，2026-11），
    // 沒有公布基礎機率，所以只顯示保底計數、不評價；其他分類沒有官方保底說明，不顯示上限。
    categories: &[
        cat("limited", "special", "弦定觀測", 0, 90),
        cat("bond", "weapon", "羈點觀測", 1, 0),
        cat("standard", "standard", "角色常駐", 2, 0),
        cat("spirit", "weapon", "靈子常駐", 3, 0),
        cat("beginner", "beginner", "新手觀測", 4, 0),
    ],
    up: UpKind::None,
    up_independent: false,
    default_pity: 0,
    featured_limits: &[],
    weapon_prefix_fallback: false,
    sync: SyncKind::ImportOnly,
    auto: AutoMode::Never,
    imports: &["apurl", "csv"],
    retention: "",
    icons: "",
    prefer_catalog_name: false,
};

/// 以 accounts.game 查登記項；空字串視為終末地（舊資料）。
pub fn game_of(id: &str) -> Option<&'static Game> {
    match id {
        "" | GAME_ENDFIELD => Some(&ENDFIELD),
        GAME_ZZZ => Some(&ZZZ),
        GAME_HSR => Some(&HSR),
        GAME_SILVER => Some(&SILVER),
        GAME_GENSHIN => Some(&GENSHIN),
        GAME_WUWA => Some(&WUWA),
        GAME_ARKNIGHTS => Some(&ARKNIGHTS),
        GAME_NTE => Some(&NTE),
        GAME_ARKNIGHTS_YOSTAR => Some(&ARKNIGHTS_YOSTAR),
        GAME_PROMILIA => Some(&PROMILIA),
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
    /// 圖鑑（圖片與繁中名）用的遊戲 ID。
    pub fn icon_game(&self) -> &'static str {
        if self.icons.is_empty() {
            self.id
        } else {
            self.icons
        }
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
    pub sync: SyncKind,
    pub auto: AutoMode,
    pub imports: Vec<String>,
    pub retention: String,
    /// 有沒有 UP 判定資料
    pub has_up: bool,
    /// 圖片與繁中名用哪一款的圖鑑
    pub icon_game: String,
    pub prefer_catalog_name: bool,
    /// 有沒有任何卡池有官方機率模型（沒有就整款不評價，例如異環、藍色星原）
    pub rated: bool,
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
                sync: g.sync,
                auto: g.auto,
                imports: g.imports.iter().map(|s| s.to_string()).collect(),
                retention: g.retention.into(),
                has_up: g.up != UpKind::None,
                icon_game: g.icon_game().into(),
                prefer_catalog_name: g.prefer_catalog_name,
                rated: cats.iter().any(|c| crate::rating::model_for(g.id, c.native).is_some()),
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
        let unrated: Vec<String> = game_views().into_iter().filter(|g| !g.rated).map(|g| g.id).collect();
        assert_eq!(unrated, vec![GAME_NTE.to_string(), GAME_PROMILIA.to_string()], "沒有公開機率的遊戲整款不評價");
        assert_eq!(pity_max_for(GAME_ENDFIELD, "weapon_new"), 40);
        assert_eq!(pity_max_for(GAME_ENDFIELD, "E_Unknown"), 80);
        assert_eq!(pity_max_for(GAME_ZZZ, "9"), 90);
        assert_eq!(pity_max_for(GAME_SILVER, "standard"), 80);
        assert_eq!(game_of(GAME_ZZZ).unwrap().tier_of_rank(4), 3);
        assert_eq!(game_of("").unwrap().id, GAME_ENDFIELD);
        assert_eq!(game_views().len(), GAME_ORDER.len());
        assert!(GAME_ORDER.iter().all(|g| game_of(g).map(|x| x.id) == Some(*g)), "登記表與順序一致");
        assert_eq!(pity_max_for(GAME_WUWA, "5"), 50);
        assert_eq!(pity_max_for(GAME_ARKNIGHTS, "new_fest"), 99, "不認得的明日方舟類別用預設 99");
        assert_eq!(game_of(GAME_ARKNIGHTS).unwrap().tier_of_rank(6), 3);
        assert_eq!(game_of(GAME_GENSHIN).unwrap().auto, AutoMode::AfterFirstManual);
        assert_eq!(category_order(GAME_HSR, "1"), 4);
        assert_eq!(pool_type_name(GAME_HSR, "99"), "99");
        assert_eq!(game_of(GAME_ARKNIGHTS_YOSTAR).unwrap().icon_game(), GAME_ARKNIGHTS, "日英韓服沿用台服圖鑑");
        assert_eq!(game_of(GAME_GENSHIN).unwrap().icon_game(), GAME_GENSHIN);
        assert_eq!(pity_max_for(GAME_ARKNIGHTS_YOSTAR, "other"), 0, "不確定的卡池不顯示保底");
        assert_eq!(pity_max_for(GAME_ARKNIGHTS_YOSTAR, "bogus"), 0);
        assert_eq!(pity_max_for(GAME_PROMILIA, "limited"), 90);
        assert_eq!(pity_max_for(GAME_PROMILIA, "standard"), 0);
    }
}
