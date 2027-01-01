//! 運氣評價（理論值）：把「每次出金所用抽數」與官方機率推得的理論分布比較。
//! 與 Go 版 rating.go 一致：模型、來源字串、等級門檻、樣本下限都相同。
//!
//! 模型：第 k 抽出金機率 p_k = base（k < soft），之後每抽加 step，第 hard 抽必出。
//! 若官方只公布綜合機率，step 由綜合機率反推（calibrate）。

use crate::games::{self, GAME_ARKNIGHTS, GAME_ARKNIGHTS_YOSTAR, GAME_ENDFIELD, GAME_GENSHIN, GAME_HSR, GAME_SILVER, GAME_WUWA, GAME_ZZZ};
use crate::observed::{self, Window};
use crate::record::Record;
use crate::stats::{round2, PoolStats, SixStar};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default)]
pub struct PityModel {
    pub base: f64,
    pub soft_start: i32,
    pub step: f64,
    pub hard: i32,
    pub consolidated: f64,
    pub calibrate: bool,
    pub target: &'static str,
    pub source: &'static str,
    pub source_date: &'static str,
    pub note: String,
    pub pmf: Vec<f64>,
    /// 曲線模型用（白銀之城）；peak_pull 為 0 時是線性模型（每抽 +step）。
    pub peak: f64,
    pub peak_pull: i32,
    pub power: f64,
}

impl PityModel {
    /// 曲線模型：官方只公布「第 peak_pull 抽達到 peak」，中間的逐抽機率照指數 power 的曲線上升。
    pub fn curve(&self) -> bool {
        self.soft_start > 0 && self.peak_pull > self.soft_start
    }
    /// 線性模型的 param 是每抽增加量；曲線模型的 param 是指數。
    fn hazard(&self, k: i32, param: f64) -> f64 {
        if k >= self.hard {
            return 1.0;
        }
        let mut p = self.base;
        if self.soft_start > 0 && k >= self.soft_start {
            if self.curve() {
                let x = (k - self.soft_start + 1) as f64 / (self.peak_pull - self.soft_start + 1) as f64;
                p += (self.peak - self.base) * x.powf(param);
            } else {
                p += (k - self.soft_start + 1) as f64 * param;
            }
        }
        p.max(0.0).min(1.0)
    }
    fn param(&self) -> f64 {
        if self.curve() {
            self.power
        } else {
            self.step
        }
    }
    fn pmf_with(&self, param: f64) -> Vec<f64> {
        let mut out = vec![0.0; self.hard as usize];
        let mut surv = 1.0;
        for k in 1..=self.hard {
            let h = self.hazard(k, param);
            out[(k - 1) as usize] = surv * h;
            surv *= 1.0 - h;
        }
        out
    }
    fn finish(mut self) -> Self {
        if self.calibrate && self.consolidated > 0.0 && self.soft_start > 0 {
            let target = 1.0 / self.consolidated;
            // 線性：每抽加越多，期望抽數越少。曲線：指數越大，機率升得越晚，期望抽數越多。
            let curve = self.curve();
            let (mut lo, mut hi) = if curve { (0.01f64, 30.0f64) } else { (0.0f64, 1.0f64) };
            for _ in 0..100 {
                let mid = (lo + hi) / 2.0;
                let too_long = mean_of(&self.pmf_with(mid)) > target;
                if too_long != curve {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            if curve {
                self.power = (lo + hi) / 2.0;
            } else {
                self.step = (lo + hi) / 2.0;
            }
        }
        self.pmf = self.pmf_with(self.param());
        self
    }
    pub fn expected(&self) -> f64 {
        mean_of(&self.pmf)
    }
    /// 第 k 抽的條件機率（供示範資料模擬）
    pub fn hazard_at(&self, k: i32) -> f64 {
        self.hazard(k, self.param())
    }
}

/// 百分比，最多一位小數（30.0 → "30"）。
fn pct1(x: f64) -> String {
    let s = format!("{:.1}", x * 100.0);
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

pub fn mean_of(pmf: &[f64]) -> f64 {
    pmf.iter().enumerate().map(|(i, p)| (i + 1) as f64 * p).sum()
}

#[derive(Clone, Copy, Debug)]
pub struct WinModel {
    pub p: f64,
    pub source: &'static str,
    pub source_date: &'static str,
}

const SRC_HSR: &str = "崩壞：星穹鐵道遊戲內躍遷詳情公示（基礎機率、保底、綜合機率）";
const SRC_ZZZ: &str = "絕區零遊戲內調頻詳情公示（基礎機率、保底、綜合機率）";
const SRC_ENDFIELD: &str = "GameWith 攻略整理之遊戲內機率（gamewith.net/akendfield/72373），非官方公示原文";
const SRC_GENSHIN: &str = "原神遊戲內祈願詳情公示（基礎機率、保底、綜合機率）";
const SRC_WUWA: &str = "鳴潮遊戲內喚取說明（基礎 0.8%、綜合 1.8%、80 次內必得；經萌娘百科「鳴潮/喚取」轉錄核對）";
const SRC_ARKNIGHTS: &str = "明日方舟遊戲內尋訪說明（6★ 基礎 2%，連續 50 次沒有 6★ 後每次 +2%）";
const SRC_ARKNIGHTS_YOSTAR: &str = "明日方舟日／英／韓服遊戲內尋訪說明，與國服同一套規則（6★ 基礎 2%，連續 50 次沒有 6★ 後每次 +2%；經 Arknights Terra Wiki「Headhunting」整理核對）";
const SRC_SILVER: &str = "白銀之城官網公告「《白銀之城》工作室信箋」（silverpalace.elementagames.com/zh-tw/newsDetail?id=375；到 2026-12-31 的公告都沒有再改機率）";

fn hoyo_model(base: f64, soft: i32, hard: i32, cons: f64, src: &'static str) -> PityModel {
    PityModel {
        base,
        soft_start: soft,
        step: 0.0,
        hard,
        consolidated: cons,
        calibrate: true,
        target: "出金",
        source: src,
        source_date: "長期公示",
        note: format!("官方未公布遞增方式：假設自第 {} 抽起線性遞增，幅度由官方綜合機率 {:.2}% 反推。", soft, cons * 100.0),
        pmf: vec![],
        ..Default::default()
    }
    .finish()
}

struct Models {
    pity: HashMap<String, PityModel>,
    win: HashMap<String, WinModel>,
}

fn models() -> &'static Models {
    static M: OnceLock<Models> = OnceLock::new();
    M.get_or_init(|| {
        let mut pity = HashMap::new();
        let mut win = HashMap::new();
        let ef = || {
            PityModel {
                base: 0.008,
                soft_start: 66,
                step: 0.05,
                hard: 80,
                consolidated: 0.0,
                calibrate: false,
                target: "6★",
                source: SRC_ENDFIELD,
                source_date: "2026-01-30",
                note: "基礎 0.8%，第 65 抽後每抽 +5%，第 80 抽必出 6★。".into(),
                pmf: vec![],
                ..Default::default()
            }
            .finish()
        };
        for nt in ["E_CharacterGachaPoolType_Special", "E_CharacterGachaPoolType_Rerun", "E_CharacterGachaPoolType_Joint", "E_CharacterGachaPoolType_Standard"] {
            pity.insert(format!("{GAME_ENDFIELD}|{nt}"), ef());
        }
        for nt in ["weapon_special", "weapon_rerun", "weapon_constant"] {
            pity.insert(
                format!("{GAME_ENDFIELD}|{nt}"),
                PityModel {
                    base: 0.04,
                    soft_start: 0,
                    step: 0.0,
                    hard: 40,
                    consolidated: 0.0,
                    calibrate: false,
                    target: "6★ 武器",
                    source: SRC_ENDFIELD,
                    source_date: "2026-01-30",
                    note: "單件 6★ 機率 4%，4 次申領（40 件）內必出；以單件近似，未模擬十件一組。".into(),
                    pmf: vec![],
                    ..Default::default()
                }
                .finish(),
            );
        }
        for nt in ["11", "21", "1"] {
            pity.insert(format!("{GAME_HSR}|{nt}"), hoyo_model(0.006, 74, 90, 0.016, SRC_HSR));
        }
        for nt in ["12", "22"] {
            pity.insert(format!("{GAME_HSR}|{nt}"), hoyo_model(0.008, 66, 80, 0.0187, SRC_HSR));
        }
        win.insert(format!("{GAME_ENDFIELD}|E_CharacterGachaPoolType_Special"), WinModel { p: 0.5, source: SRC_ENDFIELD, source_date: "2026-01-30" });
        for (nt, p) in [("11", 0.5), ("21", 0.5), ("12", 0.75), ("22", 0.75)] {
            win.insert(format!("{GAME_HSR}|{nt}"), WinModel { p, source: SRC_HSR, source_date: "長期公示" });
        }
        for nt in ["2", "1"] {
            pity.insert(format!("{GAME_ZZZ}|{nt}"), hoyo_model(0.006, 74, 90, 0.016, SRC_ZZZ));
        }
        for nt in ["3", "5"] {
            pity.insert(format!("{GAME_ZZZ}|{nt}"), hoyo_model(0.01, 66, 80, 0.02, SRC_ZZZ));
        }
        win.insert(format!("{GAME_ZZZ}|2"), WinModel { p: 0.5, source: SRC_ZZZ, source_date: "長期公示" });
        win.insert(format!("{GAME_ZZZ}|3"), WinModel { p: 0.75, source: SRC_ZZZ, source_date: "長期公示" });

        // 原神：與星鐵相同的公示方式（角色 0.6%／1.6%／90，武器 0.7%／1.85%／80）。新手祈願只有 20 抽，不評。
        for nt in ["301", "500", "200"] {
            pity.insert(format!("{GAME_GENSHIN}|{nt}"), hoyo_model(0.006, 74, 90, 0.016, SRC_GENSHIN));
        }
        pity.insert(format!("{GAME_GENSHIN}|302"), hoyo_model(0.007, 63, 80, 0.0185, SRC_GENSHIN));
        // 鳴潮：角色與武器池同為基礎 0.8%、綜合 1.8%、80 抽必出；新手喚取 50 抽另計，不評。
        for nt in ["1", "2", "3", "4", "6", "8", "9", "10", "11", "12", "13"] {
            pity.insert(format!("{GAME_WUWA}|{nt}"), PityModel { source_date: "2026-12-23", ..hoyo_model(0.008, 66, 80, 0.018, SRC_WUWA) });
        }
        // 明日方舟：官方公布完整規則，不用反推；第 99 抽機率到 100%。各類別共用同一模型。
        pity.insert(
            format!("{GAME_ARKNIGHTS}|*"),
            PityModel {
                base: 0.02,
                soft_start: 51,
                step: 0.02,
                hard: 99,
                consolidated: 0.0,
                calibrate: false,
                target: "6★",
                source: SRC_ARKNIGHTS,
                source_date: "長期公示",
                note: "6★ 基礎 2%，連續 50 次沒有 6★ 後，第 51 次起每次 +2%，第 99 次必出。限定池每期各自計算，這裡按類別合計，跨期的間隔可能偏長。".into(),
                pmf: vec![],
                ..Default::default()
            }
            .finish(),
        );

        // 明日方舟日／英／韓服：沿用國服規則；只評能分類的四種卡池（新手、必得與不認得的歸「其他」，不評）。
        for nt in ["limited", "linkage", "standard", "classic"] {
            pity.insert(
                format!("{GAME_ARKNIGHTS_YOSTAR}|{nt}"),
                PityModel {
                    base: 0.02,
                    soft_start: 51,
                    step: 0.02,
                    hard: 99,
                    consolidated: 0.0,
                    calibrate: false,
                    target: "6★",
                    source: SRC_ARKNIGHTS_YOSTAR,
                    source_date: "2026-12-23",
                    note: "6★ 基礎 2%，連續 50 次沒有 6★ 後，第 51 次起每次 +2%，第 99 次必出。官方紀錄只保留約 90 天，最早一段的抽數可能不完整；限定池每期各自計算，這裡按分類合計。".into(),
                    pmf: vec![],
                    ..Default::default()
                }
                .finish(),
            );
        }

        // 白銀之城：官方公布基礎機率、「第幾抽達到多少」、保底與綜合機率（公告 id=375），沒公布中間每一抽的機率。
        // 推算：中間照 (k − 65)^指數 的曲線上升，指數用官方綜合機率反推，讓模型的綜合機率等於官方值。
        let sp = |base: f64, peak: f64, peak_pull: i32, hard: i32, cons: f64, target: &'static str, what: &str| {
            let mut m = PityModel {
                base,
                soft_start: 66,
                peak,
                peak_pull,
                power: 1.0,
                hard,
                consolidated: cons,
                calibrate: true,
                target,
                source: SRC_SILVER,
                source_date: "2026-12-19",
                ..Default::default()
            }
            .finish();
            let (b, pk, c, g) = (pct1(base), pct1(peak), pct1(cons), m.power);
            let (last, span) = (peak_pull - 1, peak_pull - 65);
            m.note = format!(
                "官方公布：{what}基礎 {b}%，第 66 抽起逐抽提升，第 {peak_pull} 抽達 {pk}%，{hard} 抽必得，綜合機率（含保底）{c}%。\
                 推算（非官方）：官方沒公布第 66～{last} 抽每一抽的機率，這裡假設照 {b}% + ({pk}% − {b}%) × ((抽數 − 65) ÷ {span})^{g:.2} 的曲線上升；\
                 指數 {g:.2} 是用官方綜合機率反推的，算出的綜合機率 {:.3}%（平均 {:.1} 抽）與官方一致。",
                100.0 / m.expected(),
                m.expected(),
            );
            m
        };
        pity.insert(format!("{GAME_SILVER}|limited"), sp(0.004, 0.30, 99, 100, 0.014, "當期限定五星", "當期限定五星角色"));
        pity.insert(format!("{GAME_SILVER}|motive"), sp(0.004, 0.144, 79, 80, 0.015, "當期限定五星動機", "當期限定五星動機"));
        for (nt, what) in [("standard", "五星角色"), ("smotive", "五星動機")] {
            pity.insert(format!("{GAME_SILVER}|{nt}"), sp(0.008, 0.358, 79, 80, 0.018, "五星", what));
        }
        Models { pity, win }
    })
}

pub fn model_for(game: &str, native: &str) -> Option<&'static PityModel> {
    let m = models();
    m.pity.get(&format!("{game}|{native}")).or_else(|| m.pity.get(&format!("{game}|*")))
}

pub fn win_model_for(game: &str, native: &str) -> Option<WinModel> {
    models().win.get(&format!("{game}|{native}")).copied()
}

pub const MIN_SAMPLES: usize = 3;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Grade {
    pub key: String,
    pub label: String,
}

pub fn grade_of(luck: f64) -> Grade {
    let (k, l) = if luck >= 95.0 {
        ("g7", "歐皇")
    } else if luck >= 80.0 {
        ("g6", "歐洲人")
    } else if luck >= 60.0 {
        ("g5", "小歐")
    } else if luck >= 40.0 {
        ("g4", "平均水準")
    } else if luck >= 20.0 {
        ("g3", "小非")
    } else if luck >= 5.0 {
        ("g2", "非洲人")
    } else {
        ("g1", "非酋")
    };
    Grade { key: k.into(), label: l.into() }
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Rating {
    pub target: String,
    pub samples: usize,
    pub mean: f64,
    pub expected: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub soft_start: i32,
    pub luck: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grade: Option<Grade>,
    pub insufficient: bool,
    pub comment: String,
    pub basis: String,
    pub source: String,
    pub source_date: String,
    pub note: String,
    pub intervals: Vec<i32>,
    pub pmf: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub win: Option<WinRate>,
    /// 評價方法：空字串＝比較完整間隔；"window"＝觀察期間（白銀之城，還沒出的抽數也算）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub method: String,
    /// 以下是 window 方法的數字：起點明確的抽數、其中出了幾次、理論平均次數、最少要幾抽才評價
    #[serde(skip_serializing_if = "is_zero64")]
    pub pulls: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub window_note: String,
    pub hits: i32,
    pub expected_hits: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub min_pulls: i32,
    pub start_known: bool,
    /// 要特別提醒的事（例如 12/19 修正前的保底異常），空字串表示沒有
    #[serde(skip_serializing_if = "String::is_empty")]
    pub notice: String,
    /// 官方公告連結（介面只能開 players::allowed_external 清單裡的網址）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<SourceLink>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct SourceLink {
    pub label: String,
    pub url: String,
}

fn is_zero(v: &i32) -> bool {
    *v == 0
}
fn is_zero64(v: &i64) -> bool {
    *v == 0
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct WinRate {
    pub wins: i32,
    pub trials: i32,
    pub p: f64,
    pub luck: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grade: Option<Grade>,
    pub insufficient: bool,
    pub comment: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    pub label: String,
}

/// n 次獨立抽樣總和的分布（index 為總和）。
fn sum_dist(pmf: &[f64], n: usize) -> Vec<f64> {
    let mut dist = vec![1.0];
    for _ in 0..n {
        let mut next = vec![0.0; dist.len() + pmf.len()];
        for (s, ps) in dist.iter().enumerate() {
            if *ps == 0.0 {
                continue;
            }
            for (k, pk) in pmf.iter().enumerate() {
                next[s + k + 1] += ps * pk;
            }
        }
        dist = next;
    }
    dist
}

const EXACT_LIMIT: usize = 60;

fn clamp100(x: f64) -> f64 {
    x.min(100.0).max(0.0)
}

fn norm_cdf(z: f64) -> f64 {
    0.5 * libm::erfc(-z / std::f64::consts::SQRT_2)
}

/// 理論玩家中「n 次總抽數比 sum 多」的比例（相等算一半），0–100。
pub fn luck_percentile(pmf: &[f64], n: usize, sum: i64) -> f64 {
    if n == 0 {
        return 0.0;
    }
    if n <= EXACT_LIMIT {
        let dist = sum_dist(pmf, n);
        let mut worse = 0.0;
        let start = (sum + 1).max(0) as usize;
        for v in dist.iter().skip(start) {
            worse += v;
        }
        if sum >= 0 && (sum as usize) < dist.len() {
            worse += dist[sum as usize] / 2.0;
        }
        return clamp100(worse * 100.0);
    }
    let mu = mean_of(pmf);
    let mut v = 0.0;
    for (i, p) in pmf.iter().enumerate() {
        let d = (i + 1) as f64 - mu;
        v += d * d * p;
    }
    let z = (sum as f64 - n as f64 * mu) / (n as f64 * v).sqrt();
    clamp100((1.0 - norm_cdf(z)) * 100.0)
}

fn lchoose(n: i32, k: i32) -> f64 {
    libm::lgamma((n + 1) as f64) - libm::lgamma((k + 1) as f64) - libm::lgamma((n - k + 1) as f64)
}

/// n 次中贏 w 次在理論上的百分位：贏得比你少的比例（相等算一半）。
pub fn binom_luck(w: i32, n: i32, p: f64) -> f64 {
    let (mut less, mut eq) = (0.0, 0.0);
    for k in 0..=n {
        let pk = (lchoose(n, k) + k as f64 * p.ln() + (n - k) as f64 * (-p).ln_1p()).exp();
        if k < w {
            less += pk;
        } else if k == w {
            eq = pk;
        }
    }
    clamp100((less + eq / 2.0) * 100.0)
}

/// 評價一組完整出金間隔（格式化小數與 Go 的 %.1f 相同：剛好落在 .5 時取偶數）。
pub fn rate_intervals(m: &PityModel, intervals: &[i32]) -> Rating {
    let mut r = Rating {
        target: m.target.into(),
        samples: intervals.len(),
        expected: round2(m.expected()),
        soft_start: m.soft_start,
        basis: "理論值".into(),
        source: m.source.into(),
        source_date: m.source_date.into(),
        note: m.note.clone(),
        intervals: intervals.to_vec(),
        pmf: m.pmf.clone(),
        ..Default::default()
    };
    if m.calibrate && !m.curve() {
        r.note = format!("{}（反推後每抽 +{:.2}%）", m.note, m.step * 100.0);
    }
    let sum: i64 = intervals.iter().map(|v| *v as i64).sum();
    if !intervals.is_empty() {
        r.mean = round2(sum as f64 / intervals.len() as f64);
    }
    if intervals.len() < MIN_SAMPLES {
        r.insufficient = true;
        r.comment = format!("樣本不足：只有 {} 次完整的{}間隔，至少需要 {} 次才評價。", intervals.len(), m.target, MIN_SAMPLES);
        return r;
    }
    r.luck = round2(luck_percentile(&m.pmf, intervals.len(), sum));
    r.grade = Some(grade_of(r.luck));
    r.comment = format!("平均 {:.1} 抽出一次{}（理論期望 {:.1} 抽），運氣勝過約 {:.0}% 的理論抽卡者。", r.mean, m.target, r.expected, r.luck);
    r
}

pub fn rate_wins(wm: WinModel, wins: i32, trials: i32) -> WinRate {
    let mut w = WinRate { wins, trials, p: wm.p, source: wm.source.into(), label: "不歪".into(), ..Default::default() };
    if (trials as usize) < MIN_SAMPLES {
        w.insufficient = true;
        w.comment = format!("樣本不足：只有 {} 次可判定的小保底。", trials);
        return w;
    }
    w.luck = round2(binom_luck(wins, trials, wm.p));
    w.grade = Some(grade_of(w.luck));
    w.comment = format!("小保底 {} 次中 {} 次抽中 UP（{:.0}%，理論 {:.0}%）。", trials, wins, wins as f64 / trials as f64 * 100.0, wm.p * 100.0);
    w
}

pub fn completed_intervals(ps: &PoolStats) -> Vec<i32> {
    ps.six_list.iter().filter(|s| !s.is_free && s.pity > 0).map(|s| s.pity).collect()
}

/// 可判定的小保底：第一金或上一金為 UP 時，這一金是小保底；UP 未知時中斷判定。
pub fn hoyo_wins(list: &[SixStar]) -> (i32, i32) {
    let (mut wins, mut trials) = (0, 0);
    let mut state = 1; // 1 小保底、0 大保底、-1 未知
    for s in list {
        let Some(up) = s.up else {
            state = -1;
            continue;
        };
        if state == 1 {
            trials += 1;
            if up {
                wins += 1;
            }
        }
        state = if up { 1 } else { 0 };
    }
    (wins, trials)
}

pub fn attach_ratings(stats: &mut [PoolStats], silver: &HashMap<String, SilverObs>) {
    for ps in stats.iter_mut() {
        let Some(m) = model_for(&ps.game, &ps.pool_type) else { continue };
        if ps.game == GAME_SILVER {
            let obs = silver.get(&ps.pool_type).cloned().unwrap_or_default();
            let mut rating = rate_silver(m, &obs, silver_glitch_at(&ps.pool_type));
            if ps.featured_limit > 0 && obs.featured + obs.off > 0 {
                let trials = obs.featured + obs.off;
                rating.win = Some(WinRate {
                    wins: obs.featured,
                    trials,
                    label: "限定".into(),
                    insufficient: (trials as usize) < MIN_SAMPLES,
                    comment: silver_win_comment(&obs),
                    ..Default::default()
                });
            }
            ps.rating = Some(rating);
            continue;
        }
        let mut rating = rate_intervals(m, &completed_intervals(ps));
        let wm = win_model_for(&ps.game, &ps.pool_type);
        let independent = games::game_of(&ps.game).map(|g| g.up_independent).unwrap_or(false);
        if ps.has_up {
            if independent {
                rating.win = independent_wins(wm, ps);
            } else if let Some(wm) = wm {
                let (w, n) = hoyo_wins(&ps.six_list);
                rating.win = Some(rate_wins(wm, w, n));
            }
        }
        ps.rating = Some(rating);
    }
}

/// 限定／非限定的說明：次數、推定與無法判斷的個數，和評價用同一份判斷。
fn silver_win_comment(obs: &SilverObs) -> String {
    let mut c = format!("可判斷的五星中，限定 {} 次、非限定 {} 次。", obs.featured, obs.off);
    if obs.inferred > 0 {
        c.push_str(&format!(
            "其中 {} 次官方紀錄沒有標示，依官方規則推定（限時池只有當期限定與常駐兩種：常駐角色算非限定；第一期的灰姑娘、石中流火之謎算限定；同一個卡池已證實官方有標示限定時，其他沒標示的算非限定）。",
            obs.inferred
        ));
    }
    if obs.breaks > 0 {
        c.push_str(&format!("另有 {} 個五星無法判斷，不計入。", obs.breaks));
    }
    c.push_str("官方沒有固定的歪率（限定機率會遞增），僅列比例、不評等。");
    c
}

fn independent_wins(wm: Option<WinModel>, ps: &PoolStats) -> Option<WinRate> {
    if ps.up_trials == 0 && ps.up_unknown == 0 {
        return None;
    }
    let mut w = match wm {
        Some(wm) => {
            let mut w = rate_wins(wm, ps.up_win_count, ps.up_trials);
            if !w.insufficient {
                w.comment = format!("{} 個 6★ 中 {} 個是 UP（{:.0}%，理論 {:.0}%）。", ps.up_trials, ps.up_win_count,
                    ps.up_win_count as f64 / ps.up_trials as f64 * 100.0, wm.p * 100.0);
            } else {
                w.comment = format!("樣本不足：只有 {} 個可判定的 6★。", ps.up_trials);
            }
            w
        }
        None => WinRate {
            wins: ps.up_win_count,
            trials: ps.up_trials,
            label: "不歪".into(),
            insufficient: (ps.up_trials as usize) < MIN_SAMPLES,
            comment: format!("可判定的 6★ 中 UP {} 個、非 UP {} 個。找不到可信的 UP 機率，只列比例、不評等。", ps.up_win_count, ps.up_trials - ps.up_win_count),
            ..Default::default()
        },
    };
    w.comment.push_str(" 免費抽出的 6★ 與單一卡池第 120 抽保證的 UP 不計入。");
    if ps.up_unknown > 0 {
        w.comment.push_str(&format!(" 另有 {} 個 6★ 的卡池不在 UP 名單（{}），標示未知、不計入。", ps.up_unknown, crate::up::the_endfield_book().source));
    }
    Some(w)
}

// ───────────── 白銀之城：觀察期間評價 ─────────────

/// 官方紀錄來源（官方紀錄頁讀進來的）。只有這兩種來源才可能確定紀錄從第一抽開始。
pub const SILVER_OFFICIAL_SOURCES: [&str; 2] = ["silver-direct", "silver-pages"];
/// 官方紀錄只能查近六個月（約 180 天）；最早一筆要在這麼多天以內，才確定沒有被截掉（留 14 天餘裕）。
pub const SILVER_SAFE_DAYS: i64 = 166;
pub const SILVER_NOTICE_URL: &str = "https://silverpalace.elementagames.com/zh-tw/newsDetail?id=375";
pub const SILVER_FIX_URL: &str = "https://silverpalace.elementagames.com/zh-tw/newsDetail?id=387";

/// 12/19 修正前的保底異常：限時劇目、限時獨白在特定情況下，下一輪限定保底計數會變成 90／70 次。
pub fn silver_glitch_at(pool: &str) -> i32 {
    match pool {
        "limited" => 90,
        "motive" => 70,
        _ => 0,
    }
}

/// 2026-12-20 00:00（伺服器時間）之前算「修正前」。官方紀錄的時間照伺服器時間存成 UTC 毫秒。
fn silver_fix_ms() -> i64 {
    chrono::NaiveDate::from_ymd_opt(2026, 12, 20).and_then(|d| d.and_hms_opt(0, 0, 0)).map(|t| t.and_utc().timestamp_millis()).unwrap_or(0)
}

/// 一個卡池的觀察結果。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SilverObs {
    /// 起點明確的觀察期間（從第一抽，或從明確的限定五星之後開始）
    pub windows: Vec<Window>,
    /// 兩端都明確的完整間隔（畫長條圖用）
    pub intervals: Vec<i32>,
    pub featured: i32,
    pub off: i32,
    /// 能確定紀錄從第一抽開始
    pub start_known: bool,
    /// 依據是起點記號（曾完整讀到最後一頁），不是最早一筆的天數
    pub start_marked: bool,
    /// 沒算進觀察期間的抽數（起點不明的開頭、未標示的五星）
    pub skipped: i32,
    /// 無法判斷限定與否的五星，觀察期間在這裡中斷
    pub breaks: i32,
    /// 紀錄沒標示、依官方規則推定限定／非限定的五星（見 silver_kind）
    pub inferred: i32,
    /// 12/19 修正前、剛好 90／70 抽出的限定間隔
    pub glitch: Vec<i32>,
}

/// 能不能確定這個卡池的紀錄是從第一抽開始。前提是全部來自官方紀錄頁、都有時間（CSV、Silver Palace Pity 備份等無法確定），再看：
///   - 有起點記號（官方讀取或逐頁匯入曾完整讀到最後一頁，當時最早一筆在安全天數內），而且記號記的最早一筆
///     就是現在最早的一筆 → 確定，不再受天數影響；
///   - 沒有記號（或記號對不上，例如紀錄被別的版本清掉重讀）→ 最早一筆要在安全天數內（沒有被六個月的查詢期限截掉）。
///
/// marked：有起點記號，而且記號記的最早一筆就是這個卡池現在最早的一筆。
pub fn silver_start_known(list: &[&Record], now_ms: i64, marked: bool) -> bool {
    if list.is_empty() || !list.iter().all(|r| SILVER_OFFICIAL_SOURCES.contains(&r.source.as_str()) && r.time_ms > 0) {
        return false;
    }
    if marked {
        return true;
    }
    let first = list.iter().map(|r| r.time_ms).min().unwrap_or(0);
    first >= now_ms - SILVER_SAFE_DAYS * 86_400_000
}

fn observe_pool(list: &[&Record], featured_pool: bool, start_known: bool, glitch_at: i32, fix_ms: i64) -> SilverObs {
    let mut o = SilverObs { start_known, ..Default::default() };
    // 進行中的期間：(完整間隔, 上次歸零後的抽數)
    let mut open: Option<(Vec<i32>, i32)> = start_known.then(|| (vec![], 0));
    for r in list {
        match open.as_mut() {
            Some(w) => w.1 += 1,
            None => o.skipped += 1,
        }
        if r.tier != 3 {
            continue;
        }
        let kind = if !featured_pool { "f" } else { r.item_type.as_str() };
        if featured_pool && r.kind_inferred {
            o.inferred += 1;
        }
        match kind {
            "f" => {
                if featured_pool {
                    o.featured += 1;
                }
                match open.as_mut() {
                    Some(w) => {
                        let v = w.1;
                        w.0.push(v);
                        o.intervals.push(v);
                        if glitch_at > 0 && v == glitch_at && r.time_ms > 0 && r.time_ms < fix_ms {
                            o.glitch.push(v);
                        }
                        w.1 = 0;
                    }
                    None => open = Some((vec![], 0)),
                }
            }
            "o" => o.off += 1,
            _ => {
                // 無法判斷是不是限定：這一抽之前的期間到此為止，等下一個明確的限定五星再開始。
                o.breaks += 1;
                if let Some((iv, since)) = open.take() {
                    o.windows.push(Window { intervals: iv, tail: since - 1 });
                    o.skipped += 1;
                }
            }
        }
    }
    if let Some((iv, since)) = open {
        o.windows.push(Window { intervals: iv, tail: since });
    }
    o
}

/// 白銀之城各卡池的觀察結果。recs 要依時間由舊到新；now_ms 用來判斷最早的紀錄有沒有被官方查詢期限截掉。
pub fn silver_observations(recs: &[Record], now_ms: i64) -> HashMap<String, SilverObs> {
    silver_observations_with(recs, now_ms, &HashMap::new())
}

/// 同 silver_observations，另外參考資料庫的起點記號（native_type → 當時最早一筆的 record_id、time_ms）。
pub fn silver_observations_with(recs: &[Record], now_ms: i64, starts: &HashMap<String, (String, i64)>) -> HashMap<String, SilverObs> {
    let mut by_pool: HashMap<String, Vec<&Record>> = HashMap::new();
    // 各卡池資料庫裡最早的一筆（含免費、贈禮），用來核對起點記號
    let mut firsts: HashMap<&str, &Record> = HashMap::new();
    for r in recs {
        if r.game != GAME_SILVER {
            continue;
        }
        firsts.entry(r.pool_type.as_str()).or_insert(r);
        if !r.gift && !r.is_free {
            by_pool.entry(r.pool_type.clone()).or_default().push(r);
        }
    }
    let fix = silver_fix_ms();
    let g = games::game_of(GAME_SILVER);
    by_pool
        .into_iter()
        .map(|(pool, list)| {
            let featured = g.map(|g| g.featured_limit(&pool) > 0).unwrap_or(false);
            let marked = match (starts.get(&pool), firsts.get(pool.as_str())) {
                (Some((id, ms)), Some(f)) => f.seq_id == *id && f.time_ms == *ms,
                _ => false,
            };
            let known = silver_start_known(&list, now_ms, marked);
            let mut o = observe_pool(&list, featured, known, silver_glitch_at(&pool), fix);
            o.start_marked = known && marked;
            (pool, o)
        })
        .collect()
}

/// 白銀之城的評價：觀察期間的抽數至少要一輪保底（hard）才評價。
pub fn rate_silver(m: &PityModel, obs: &SilverObs, glitch_at: i32) -> Rating {
    let mut r = Rating {
        target: m.target.into(),
        samples: obs.intervals.len(),
        expected: round2(m.expected()),
        soft_start: m.soft_start,
        basis: "理論值".into(),
        source: m.source.into(),
        source_date: m.source_date.into(),
        note: m.note.clone(),
        intervals: obs.intervals.clone(),
        pmf: m.pmf.clone(),
        method: "window".into(),
        min_pulls: m.hard,
        start_known: obs.start_known,
        links: vec![SourceLink { label: "官方公告：工作室信箋（2026-12-19，機率與保底修正）".into(), url: SILVER_NOTICE_URL.into() }],
        ..Default::default()
    };
    if glitch_at > 0 {
        r.note.push_str(&format!(
            " 官方 12/19 公告：修正前，限時劇目與限時獨白在特定情況下，下一輪的限定保底計數會分別變成 90 次與 70 次，已於 12/19 修正；官方沒說是哪些情況，這裡一律照公示規則（{} 抽必得）計算。",
            m.hard
        ));
        r.links.push(SourceLink { label: "官方公告：修復與改良調整說明（2026-12-31）".into(), url: SILVER_FIX_URL.into() });
    }
    let pulls: i64 = obs.windows.iter().map(|w| w.pulls()).sum();
    let hits: usize = obs.windows.iter().map(|w| w.hits()).sum();
    r.pulls = pulls;
    r.hits = hits as i32;
    if hits > 0 {
        r.mean = round2(pulls as f64 / hits as f64);
    }
    let start = if obs.start_marked {
        "紀錄確定是從第一抽開始（全部來自官方紀錄頁，而且曾完整讀到最後一頁、當時最早一筆還在官方可查的期間內），從第一抽算起。".to_string()
    } else if obs.start_known {
        "紀錄確定是從第一抽開始（全部來自官方紀錄頁，而且最早一筆還在官方可查的期間內），從第一抽算起。".to_string()
    } else {
        format!("不能確定紀錄是從第一抽開始（例如手動匯入、備份檔，或最早的紀錄可能已超過官方可查的六個月），所以從第一個{}之後才開始算。", m.target)
    };
    let inferred = if obs.inferred > 0 { format!("有 {} 個五星紀錄沒標示是不是限定，依官方規則判斷後照常計算。", obs.inferred) } else { String::new() };
    let broken = if obs.breaks > 0 { format!("另有 {} 個五星無法判斷是不是限定，前後分段計算，這幾抽不算。", obs.breaks) } else { String::new() };
    r.window_note = format!("{start}{inferred}{broken}沒算進去的抽數共 {} 抽。", obs.skipped);
    if !obs.glitch.is_empty() {
        r.notice = format!(
            "你的紀錄裡有 {} 次{}剛好在第 {glitch_at} 抽出現，而且是在 12/19 修正之前。官方公告說，修正前在特定情況下下一輪的限定保底會變成 {glitch_at} 次（官方沒說是哪些情況），這可能與此有關；評價仍照官方公示的規則計算，沒有為此調整。",
            obs.glitch.len(),
            m.target
        );
    }
    if pulls < m.hard as i64 {
        r.insufficient = true;
        r.comment = if obs.windows.is_empty() {
            format!("樣本不足：還沒有可確定的起點。不能確定紀錄是從第一抽開始，所以要從第一個{}之後算起，累積 {} 抽才評價。", m.target, m.hard)
        } else {
            format!("樣本不足：從可確定的起點算起只有 {pulls} 抽，至少要 {} 抽（一輪保底）才評價。", m.hard)
        };
        return r;
    }
    let o = observed::rate_windows(&m.pmf, &obs.windows);
    r.expected_hits = round2(o.expected_hits);
    r.luck = round2(o.luck);
    r.grade = Some(grade_of(r.luck));
    r.comment = format!(
        "從可確定的起點算起 {pulls} 抽，出了 {hits} 次{}（理論平均 {:.1} 次，還沒出的抽數也算進去），運氣勝過約 {:.0}% 的理論抽卡者。",
        m.target, r.expected_hits, r.luck
    );
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consolidated_matches_official() {
        // 與 Go 版 rating_test 一致：反推後的期望值 = 1 / 綜合機率
        let m = model_for(GAME_HSR, "11").unwrap();
        assert!((m.expected() - 62.5).abs() < 0.01, "{}", m.expected());
        let m = model_for(GAME_ZZZ, "3").unwrap();
        assert!((m.expected() - 50.0).abs() < 0.01);
        let total: f64 = model_for(GAME_ENDFIELD, "weapon_special").unwrap().pmf.iter().sum();
        assert!((total - 1.0).abs() < 1e-9);
        // 白銀之城：三種模型都要等於官方綜合機率（誤差 0.005 個百分點內），而且官方公布的那一點要對得上。
        for (nt, cons, peak_pull, peak, hard) in
            [("limited", 0.014, 99, 0.30, 100), ("motive", 0.015, 79, 0.144, 80), ("standard", 0.018, 79, 0.358, 80), ("smotive", 0.018, 79, 0.358, 80)]
        {
            let s = model_for(GAME_SILVER, nt).unwrap();
            let got = 100.0 / s.expected();
            assert!((got - cons * 100.0).abs() < 0.005, "{nt} {got}");
            assert!((s.hazard_at(peak_pull) - peak).abs() < 1e-12, "{nt}");
            assert_eq!(s.hazard_at(hard), 1.0);
            assert!((s.hazard_at(65) - s.base).abs() < 1e-12 && s.hazard_at(66) > s.base);
            let total: f64 = s.pmf.iter().sum();
            assert!((total - 1.0).abs() < 1e-9);
            assert!(s.note.contains("官方公布") && s.note.contains("推算（非官方）"), "{}", s.note);
        }
    }

    fn srec(pool: &str, tier: i32, kind: &str, time_ms: i64, source: &str) -> Record {
        Record { game: GAME_SILVER.into(), pool_type: pool.into(), tier, item_type: kind.into(), time_ms, source: source.into(), ..Default::default() }
    }

    /// 2026-12-15 00:00 起每抽加一分鐘。
    fn t(i: i64) -> i64 {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 15).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis() + i * 60_000
    }
    fn now_jan() -> i64 {
        chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis()
    }

    /// 依「每次出貨前墊幾抽」造紀錄（最後 tail 抽沒出）。
    fn pulls(pool: &str, gaps: &[i32], tail: i32, source: &str) -> Vec<Record> {
        let mut out = vec![];
        for g in gaps {
            for _ in 1..*g {
                out.push(srec(pool, 1, "", t(out.len() as i64), source));
            }
            out.push(srec(pool, 3, "f", t(out.len() as i64), source));
        }
        for _ in 0..tail {
            out.push(srec(pool, 1, "", t(out.len() as i64), source));
        }
        out
    }

    #[test]
    fn silver_start_marker_replaces_the_day_limit_only_when_it_still_matches() {
        let mut recs = pulls("limited", &[40, 70], 20, "silver-direct");
        for (i, r) in recs.iter_mut().enumerate() {
            r.seq_id = (i + 1).to_string();
        }
        let late = chrono::NaiveDate::from_ymd_opt(2027, 12, 1).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis();
        let obs = |recs: &[Record], mark: Option<(&str, i64)>| {
            let starts: HashMap<String, (String, i64)> = mark.map(|(id, ms)| ("limited".to_string(), (id.to_string(), ms))).into_iter().collect();
            silver_observations_with(recs, late, &starts).remove("limited").unwrap()
        };
        // 沒有記號：最早一筆超過 166 天，不能確定
        assert!(!obs(&recs, None).start_known);
        // 有記號而且對得上：確定，不受天數影響
        let o = obs(&recs, Some(("1", t(0))));
        assert!(o.start_known && o.start_marked);
        assert_eq!(o.windows[0].pulls(), 130);
        // 記號對不上（紀錄被清掉重讀，最早一筆不同）：退回天數判斷
        assert!(!obs(&recs, Some(("1", t(0) + 1))).start_known);
        assert!(!obs(&recs[1..], Some(("1", t(0)))).start_known);
        // 之後混進非官方來源：不能確定
        let mut mixed = recs.clone();
        mixed[50].source = "silver-manual".into();
        assert!(!obs(&mixed, Some(("1", t(0)))).start_known);
        // 近期的紀錄沒有記號也照舊用天數判斷
        let o = silver_observations_with(&recs, now_jan(), &HashMap::new()).remove("limited").unwrap();
        assert!(o.start_known && !o.start_marked);
    }

    #[test]
    fn silver_start_is_only_trusted_for_official_recent_records() {
        let recs = pulls("limited", &[40, 70], 20, "silver-direct");
        let o = &silver_observations(&recs, now_jan())["limited"];
        assert!(o.start_known);
        assert_eq!(o.windows, vec![Window { intervals: vec![40, 70], tail: 20 }]);
        assert_eq!((o.skipped, o.intervals.clone()), (0, vec![40, 70]));
        // 手動匯入、備份、舊版示範資料：第一段丟掉，從第一個限定之後算
        for src in ["silver-manual", "silver-palace-pity", "demo", ""] {
            let o = &silver_observations(&pulls("limited", &[40, 70], 20, src), now_jan())["limited"];
            assert!(!o.start_known, "{src}");
            assert_eq!(o.windows, vec![Window { intervals: vec![70], tail: 20 }]);
            assert_eq!((o.skipped, o.intervals.clone()), (40, vec![70]));
        }
        // 官方來源混了一筆手動匯入，也不能確定
        let mut mixed = pulls("limited", &[40, 70], 20, "silver-direct");
        mixed[5].source = "silver-manual".into();
        assert!(!silver_observations(&mixed, now_jan())["limited"].start_known);
        // 沒有時間也不能確定
        let mut no_time = pulls("limited", &[40], 0, "silver-pages");
        no_time[0].time_ms = 0;
        assert!(!silver_observations(&no_time, now_jan())["limited"].start_known);
        // 最早一筆已接近官方六個月的查詢期限：可能被截掉，不能確定
        // 最早一筆在 2026-12-15：166 天後是 2027-05-30
        assert!(silver_observations(&recs, now_jan() + 145 * 86_400_000)["limited"].start_known);
        assert!(!silver_observations(&recs, now_jan() + 155 * 86_400_000)["limited"].start_known);
    }

    #[test]
    fn silver_unknown_five_star_splits_the_window_and_off_banner_does_not() {
        let mut recs = pulls("limited", &[30], 0, "silver-direct");
        for _ in 0..9 {
            recs.push(srec("limited", 1, "", t(recs.len() as i64), "silver-direct"));
        }
        recs.push(srec("limited", 3, "o", t(recs.len() as i64), "silver-direct")); // 歪：不中斷
        for _ in 0..4 {
            recs.push(srec("limited", 1, "", t(recs.len() as i64), "silver-direct"));
        }
        recs.push(srec("limited", 3, "", t(recs.len() as i64), "silver-direct")); // 沒標示：中斷
        recs.extend(pulls("limited", &[5, 50], 7, "silver-direct"));
        let o = &silver_observations(&recs, now_jan())["limited"];
        // 第一段：30 出貨，之後 14 抽沒出（第 15 抽是沒標示的五星）；第二段從下一個明確的限定之後算
        assert_eq!(o.windows, vec![Window { intervals: vec![30], tail: 14 }, Window { intervals: vec![50], tail: 7 }]);
        assert_eq!((o.featured, o.off, o.breaks), (3, 1, 1));
        // 沒算的：沒標示的那一抽、以及第二段開始前的 5 抽
        assert_eq!(o.skipped, 1 + 5);
        // 固定劇目：任何五星都是出貨
        let std: Vec<Record> = pulls("standard", &[20, 60], 3, "silver-direct");
        let o = &silver_observations(&std, now_jan())["standard"];
        assert_eq!(o.windows, vec![Window { intervals: vec![20, 60], tail: 3 }]);
    }

    #[test]
    fn silver_glitch_notice_only_for_exact_interval_before_the_fix() {
        let m = model_for(GAME_SILVER, "limited").unwrap();
        let o = &silver_observations(&pulls("limited", &[10, 90, 60], 5, "silver-direct"), now_jan())["limited"];
        assert_eq!(o.glitch, vec![90]);
        let r = rate_silver(m, o, silver_glitch_at("limited"));
        assert!(r.notice.contains("第 90 抽") && r.notice.contains("12/19"), "{}", r.notice);
        assert!(r.links.iter().any(|l| l.url == SILVER_NOTICE_URL) && r.links.iter().any(|l| l.url == SILVER_FIX_URL));
        assert!(crate::players::allowed_external(SILVER_NOTICE_URL) && crate::players::allowed_external(SILVER_FIX_URL));
        // 89 抽、或 90 抽但在修正之後：不提
        assert!(silver_observations(&pulls("limited", &[10, 89], 0, "silver-direct"), now_jan())["limited"].glitch.is_empty());
        let mut late = pulls("limited", &[10, 90], 0, "silver-direct");
        let shift = 10 * 86_400_000;
        for r in late.iter_mut() {
            r.time_ms += shift;
        }
        assert!(silver_observations(&late, now_jan())["limited"].glitch.is_empty());
        // 手動匯入但有時間：間隔完整（從第一個限定之後算）就照樣提
        assert_eq!(silver_observations(&pulls("limited", &[10, 90], 0, "silver-manual"), now_jan())["limited"].glitch, vec![90]);
        // 沒有時間（不知道是不是修正前）：不提
        let mut no_time = pulls("limited", &[10, 90], 0, "silver-manual");
        for r in no_time.iter_mut() {
            r.time_ms = 0;
        }
        assert!(silver_observations(&no_time, now_jan())["limited"].glitch.is_empty());
        // 限時獨白看 70 抽；固定劇目不看
        assert_eq!(silver_observations(&pulls("motive", &[70, 70], 0, "silver-direct"), now_jan())["motive"].glitch, vec![70, 70]);
        assert!(silver_observations(&pulls("standard", &[70, 90], 0, "silver-direct"), now_jan())["standard"].glitch.is_empty());
        let r = rate_silver(model_for(GAME_SILVER, "standard").unwrap(), &SilverObs::default(), silver_glitch_at("standard"));
        assert!(r.notice.is_empty() && !r.note.contains("90 次"));
    }

    #[test]
    fn silver_sample_threshold_is_one_full_pity() {
        let m = model_for(GAME_SILVER, "limited").unwrap();
        let rate = |gaps: &[i32], tail: i32, src: &str| {
            let o = silver_observations(&pulls("limited", gaps, tail, src), now_jan()).remove("limited").unwrap_or_default();
            rate_silver(m, &o, 90)
        };
        let r = rate(&[], 0, "silver-manual");
        assert!(r.insufficient && r.comment.contains("還沒有可確定的起點"), "{}", r.comment);
        let r = rate(&[30], 69, "silver-direct");
        assert!(r.insufficient && r.grade.is_none() && r.comment.contains("99 抽"), "{}", r.comment);
        let r = rate(&[30], 70, "silver-direct");
        assert!(!r.insufficient && r.grade.is_some() && r.comment.contains("100 抽"), "{}", r.comment);
        assert_eq!((r.pulls, r.hits, r.min_pulls, r.method.as_str()), (100, 1, 100, "window"));
        // 抽數少、只出過一次很快的：舊方法只看那一次，新方法把後面還沒出的抽數也算進去
        let fast = rate(&[10], 20, "silver-direct");
        assert!(fast.insufficient, "{}", fast.pulls);
        // 同樣 105 抽、出 1 次：第 10 抽就出的比第 100 抽才出的歐
        let early = rate(&[10], 95, "silver-direct");
        let late = rate(&[100], 5, "silver-direct");
        assert!(!early.insufficient && early.luck > late.luck, "{} {}", early.luck, late.luck);
        assert!(late.luck < 20.0, "{}", late.luck);
        // 只算完整間隔的舊方法會說 10 抽就出、極歐
        assert!(rate_intervals(m, &[10, 10, 10]).luck > 95.0);
        // 出得多比較歐
        assert!(rate(&[20, 20, 20, 20, 20], 0, "silver-direct").luck > rate(&[100], 0, "silver-direct").luck);
    }

    #[test]
    fn silver_window_rating_is_unbiased_in_a_small_simulation() {
        // 完整的驗收數字在報告裡（examples/luck_sim.rs）；這裡用固定種子的小模擬防止退步。
        use rand::{Rng, SeedableRng};
        let mut rng = rand::rngs::StdRng::seed_from_u64(20270101);
        for (nt, n) in [("limited", 150i64), ("limited", 400), ("motive", 150), ("standard", 250)] {
            let m = model_for(GAME_SILVER, nt).unwrap();
            let table = observed::Joint::new(&m.pmf, &[n]);
            let (mut sum, mut cnt) = (0.0, 0);
            for _ in 0..3000 {
                let (mut iv, mut k) = (vec![], 0);
                for _ in 0..n {
                    k += 1;
                    if rng.gen::<f64>() < m.hazard_at(k) {
                        iv.push(k);
                        k = 0;
                    }
                }
                sum += table.luck(iv.len(), &[k]);
                cnt += 1;
            }
            let mean = sum / cnt as f64;
            assert!((mean - 50.0).abs() < 2.5, "{nt} {n} {mean}");
        }
    }

    #[test]
    fn grades_and_samples() {
        let m = model_for(GAME_ENDFIELD, "E_CharacterGachaPoolType_Special").unwrap();
        let r = rate_intervals(m, &[10, 20]);
        assert!(r.insufficient && r.grade.is_none());
        let lucky = rate_intervals(m, &[5, 6, 7, 8]);
        assert_eq!(lucky.grade.unwrap().label, "歐皇");
        let bad = rate_intervals(m, &[80, 80, 79, 80]);
        assert_eq!(bad.grade.unwrap().label, "非酋");
        assert_eq!(grade_of(50.0).label, "平均水準");
        // 大樣本走常態近似
        let many: Vec<i32> = (0..100).map(|_| 50).collect();
        let r = rate_intervals(m, &many);
        assert!(r.luck > 0.0 && r.luck < 100.0);
    }

    #[test]
    fn binomial() {
        let v = binom_luck(5, 10, 0.5);
        assert!((v - 50.0).abs() < 1e-9);
        assert!(binom_luck(10, 10, 0.5) > 99.0);
    }

    #[test]
    fn hoyo_win_states() {
        let s = |up: Option<bool>| SixStar { up, ..Default::default() };
        // UP（小保底贏）、歪、UP（大保底，不計）、UP（小保底贏）
        let (w, n) = hoyo_wins(&[s(Some(true)), s(Some(false)), s(Some(true)), s(Some(true))]);
        assert_eq!((w, n), (2, 3));
        let (w, n) = hoyo_wins(&[s(None), s(Some(true))]);
        assert_eq!((w, n), (0, 0));
    }
}
