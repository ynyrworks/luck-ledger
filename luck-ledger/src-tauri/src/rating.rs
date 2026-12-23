//! 運氣評價（理論值）：把「每次出金所用抽數」與官方機率推得的理論分布比較。
//! 與 Go 版 rating.go 一致：模型、來源字串、等級門檻、樣本下限都相同。
//!
//! 模型：第 k 抽出金機率 p_k = base（k < soft），之後每抽加 step，第 hard 抽必出。
//! 若官方只公布綜合機率，step 由綜合機率反推（calibrate）。

use crate::games::{self, GAME_ARKNIGHTS, GAME_ARKNIGHTS_YOSTAR, GAME_ENDFIELD, GAME_GENSHIN, GAME_HSR, GAME_SILVER, GAME_WUWA, GAME_ZZZ};
use crate::record::Record;
use crate::stats::{round2, PoolStats, SixStar};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Debug)]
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
}

impl PityModel {
    fn hazard(&self, k: i32, step: f64) -> f64 {
        if k >= self.hard {
            return 1.0;
        }
        let mut p = self.base;
        if self.soft_start > 0 && k >= self.soft_start {
            p += (k - self.soft_start + 1) as f64 * step;
        }
        p.max(0.0).min(1.0)
    }
    fn pmf_with(&self, step: f64) -> Vec<f64> {
        let mut out = vec![0.0; self.hard as usize];
        let mut surv = 1.0;
        for k in 1..=self.hard {
            let h = self.hazard(k, step);
            out[(k - 1) as usize] = surv * h;
            surv *= 1.0 - h;
        }
        out
    }
    fn finish(mut self) -> Self {
        if self.calibrate && self.consolidated > 0.0 && self.soft_start > 0 {
            let target = 1.0 / self.consolidated;
            let (mut lo, mut hi) = (0.0f64, 1.0f64);
            for _ in 0..100 {
                let mid = (lo + hi) / 2.0;
                if mean_of(&self.pmf_with(mid)) > target {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            self.step = (lo + hi) / 2.0;
        }
        self.pmf = self.pmf_with(self.step);
        self
    }
    pub fn expected(&self) -> f64 {
        mean_of(&self.pmf)
    }
    /// 第 k 抽的條件機率（供示範資料模擬）
    pub fn hazard_at(&self, k: i32) -> f64 {
        self.hazard(k, self.step)
    }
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
const SRC_SILVER: &str = "白銀之城官方公告「後續優化內容及卡池機率」（silverpalace.elementagames.com/zh-tw/newsDetail?id=375，經 PTT C_Chat 轉載核對）";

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
                }
                .finish(),
            );
        }

        // 白銀之城：官方公布基礎、遞增終點與保底，遞增幅度由兩點直接算出。
        let sp = |base: f64, at: f64, at_pull: i32, hard: i32, target: &'static str, note: &str| {
            PityModel {
                base,
                soft_start: 66,
                step: (at - base) / (at_pull - 65) as f64,
                hard,
                consolidated: 0.0,
                calibrate: false,
                target,
                source: SRC_SILVER,
                source_date: "2026-12-19",
                note: note.into(),
                pmf: vec![],
            }
            .finish()
        };
        pity.insert(format!("{GAME_SILVER}|limited"), sp(0.004, 0.30, 99, 100, "當期限定五星",
            "限定五星基礎 0.4%，第 66 抽起逐抽提升，第 99 抽達 30%，100 抽必得（官方綜合 1.4%）。官方未公布逐抽數值，本模型以線性內插，算得綜合約 1.49%，略高於官方值。只計兩次限定五星之間的完整間隔。"));
        pity.insert(format!("{GAME_SILVER}|motive"), sp(0.004, 0.144, 79, 80, "當期限定五星動機",
            "限定五星動機基礎 0.4%，第 66 抽起逐抽提升，第 79 抽達 14.4%，80 抽必得（官方綜合 1.5%）。只計兩次限定之間的完整間隔。"));
        for nt in ["standard", "smotive"] {
            pity.insert(format!("{GAME_SILVER}|{nt}"), sp(0.008, 0.358, 79, 80, "五星",
                "五星基礎 0.8%，第 66 抽起逐抽提升，第 79 抽達 35.8%，80 抽必得（官方綜合 1.8%）。"));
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
}

fn is_zero(v: &i32) -> bool {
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
    if m.calibrate {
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

#[derive(Clone, Debug, Default)]
pub struct SilverFeatured {
    pub intervals: Vec<i32>,
    pub featured: i32,
    pub off: i32,
}

pub fn attach_ratings(stats: &mut [PoolStats], silver: &HashMap<String, SilverFeatured>) {
    for ps in stats.iter_mut() {
        let Some(m) = model_for(&ps.game, &ps.pool_type) else { continue };
        if ps.game == GAME_SILVER && ps.featured_limit > 0 {
            let sf = silver.get(&ps.pool_type).cloned().unwrap_or_default();
            let mut rating = rate_intervals(m, &sf.intervals);
            if sf.featured + sf.off > 0 {
                let trials = sf.featured + sf.off;
                rating.win = Some(WinRate {
                    wins: sf.featured,
                    trials,
                    label: "限定".into(),
                    insufficient: (trials as usize) < MIN_SAMPLES,
                    comment: format!("已標示的五星中，限定 {} 次、非限定 {} 次。官方沒有固定的歪率（限定機率會遞增），僅列比例、不評等。", sf.featured, sf.off),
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

/// 白銀之城限時池：兩次明確限定五星之間的間隔。第一個限定之前不計；未標示的五星中斷。
pub fn silver_featured_stats(recs: &[Record]) -> HashMap<String, SilverFeatured> {
    let mut out: HashMap<String, SilverFeatured> = HashMap::new();
    let mut since: HashMap<String, i32> = HashMap::new();
    for r in recs {
        if r.game != GAME_SILVER || r.gift {
            continue;
        }
        let Some(g) = games::game_of(&r.game) else { continue };
        if g.featured_limit(&r.pool_type) == 0 {
            continue;
        }
        let mut cur = *since.get(&r.pool_type).unwrap_or(&-1);
        if cur >= 0 {
            cur += 1;
        }
        let sf = out.entry(r.pool_type.clone()).or_default();
        if r.tier == 3 {
            match r.item_type.as_str() {
                "f" => {
                    sf.featured += 1;
                    if cur > 0 {
                        sf.intervals.push(cur);
                    }
                    cur = 0;
                }
                "o" => sf.off += 1,
                _ => cur = -1,
            }
        }
        since.insert(r.pool_type.clone(), cur);
    }
    out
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
        let s = model_for(GAME_SILVER, "limited").unwrap();
        assert!((1.0 / s.expected() - 0.0149).abs() < 0.0005, "{}", 1.0 / s.expected());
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
