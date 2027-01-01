//! 開發用：用官方機率模型模擬理論玩家，檢查運氣評價會不會因為抽數多寡而偏歐或偏非。
//!   cargo run --release --example luck_sim -- [每格人數，預設 8000]
//! 輸出 Markdown 表格（0.5.1 報告用）。只用亂數與程式內建的模型，不讀任何資料。
//!
//! 理論玩家的平均運氣應該是 50，而且 0～100 大致均勻（每一成約 10%）。

use luck_ledger_lib::games::{GAME_ARKNIGHTS, GAME_ENDFIELD, GAME_GENSHIN, GAME_HSR, GAME_SILVER, GAME_WUWA, GAME_ZZZ};
use luck_ledger_lib::observed::Joint;
use luck_ledger_lib::rating::{luck_percentile, model_for, silver_observations, PityModel, MIN_SAMPLES};
use luck_ledger_lib::record::Record;
use luck_ledger_lib::silver_kind::infer;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use std::collections::HashMap;

/// 依模型抽 n 抽，回傳每一抽有沒有出。
fn simulate(m: &PityModel, n: usize, rng: &mut StdRng) -> Vec<bool> {
    let mut k = 0;
    (0..n)
        .map(|_| {
            k += 1;
            let hit = rng.gen::<f64>() < m.hazard_at(k);
            if hit {
                k = 0;
            }
            hit
        })
        .collect()
}

/// 從某個位置起（保底計數 0）到結尾：完整間隔與最後墊的抽數。
fn split(hits: &[bool]) -> (Vec<i32>, i32) {
    let (mut iv, mut k) = (vec![], 0);
    for h in hits {
        k += 1;
        if *h {
            iv.push(k);
            k = 0;
        }
    }
    (iv, k)
}

#[derive(Default)]
struct Cell {
    lucks: Vec<f64>,
    insufficient: usize,
    total: usize,
}

impl Cell {
    fn push(&mut self, luck: Option<f64>) {
        self.total += 1;
        match luck {
            Some(l) => self.lucks.push(l),
            None => self.insufficient += 1,
        }
    }
    fn mean(&self) -> f64 {
        if self.lucks.is_empty() {
            return f64::NAN;
        }
        self.lucks.iter().sum::<f64>() / self.lucks.len() as f64
    }
    fn insuff_pct(&self) -> f64 {
        self.insufficient as f64 / self.total.max(1) as f64 * 100.0
    }
    /// 每一成的比例（%）
    fn deciles(&self) -> [f64; 10] {
        let mut d = [0.0; 10];
        for l in &self.lucks {
            d[((l / 10.0) as usize).min(9)] += 1.0;
        }
        let n = self.lucks.len().max(1) as f64;
        d.map(|x| x / n * 100.0)
    }
    /// 和均勻分布的最大差距（KS 距離，%）
    fn ks(&self) -> f64 {
        let mut v = self.lucks.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = v.len() as f64;
        let mut d: f64 = 0.0;
        for (i, x) in v.iter().enumerate() {
            let u = x / 100.0;
            d = d.max((u - i as f64 / n).abs()).max(((i + 1) as f64 / n - u).abs());
        }
        d * 100.0
    }
}

fn fmt(x: f64) -> String {
    if x.is_nan() {
        "—".into()
    } else {
        format!("{x:.1}")
    }
}

fn jan1() -> i64 {
    chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis()
}

/// 造白銀之城的紀錄（每抽一分鐘，從 2026-12-15 開始）。
fn silver_records(pool: &str, hits: &[bool], source: &str) -> Vec<Record> {
    let t0 = jan1() - 17 * 86_400_000;
    hits.iter()
        .enumerate()
        .map(|(i, h)| Record {
            game: GAME_SILVER.into(),
            pool_type: pool.into(),
            tier: if *h { 3 } else { 1 },
            item_type: if *h { "f".into() } else { String::new() },
            time_ms: t0 + i as i64 * 60_000,
            source: source.into(),
            ..Default::default()
        })
        .collect()
}

/// 0.5.0 的白銀之城模型：線性內插（沒有用官方綜合機率校準）。
fn linear_pmf(base: f64, peak: f64, peak_pull: i32, hard: i32) -> Vec<f64> {
    let step = (peak - base) / (peak_pull - 65) as f64;
    let mut out = vec![0.0; hard as usize];
    let mut s = 1.0;
    for k in 1..=hard {
        let h = if k >= hard { 1.0 } else if k >= 66 { base + (k - 65) as f64 * step } else { base };
        out[(k - 1) as usize] = s * h;
        s *= 1.0 - h;
    }
    out
}

/// 0.5.0 的算法：只算完整間隔、至少 3 次。
fn old_luck(pmf: &[f64], iv: &[i32]) -> Option<f64> {
    if iv.len() < MIN_SAMPLES {
        return None;
    }
    Some(luck_percentile(pmf, iv.len(), iv.iter().map(|v| *v as i64).sum()))
}

struct Tables {
    joints: HashMap<(usize, Vec<i64>), Joint>,
}

impl Tables {
    fn luck(&mut self, key: usize, pmf: &[f64], lens: &[i64], hits: usize, tails: &[i32]) -> f64 {
        self.joints.entry((key, lens.to_vec())).or_insert_with(|| Joint::new(pmf, lens)).luck(hits, tails)
    }
}

fn main() {
    let per: usize = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(8000);
    let mut rng = StdRng::seed_from_u64(20270101);
    let mut tabs = Tables { joints: HashMap::new() };
    println!("每格 {per} 位理論玩家（固定亂數種子 20270101）。運氣的理想值：平均 50、每一成約 10%。\n");

    // ───── 一、白銀之城 ─────
    let pools = [("limited", "限時劇目", (0.004, 0.30, 99, 100)), ("motive", "限時獨白", (0.004, 0.144, 79, 80)), ("standard", "固定劇目", (0.008, 0.358, 79, 80))];
    println!("## 白銀之城模型\n");
    println!("| 卡池 | 官方綜合 | 0.5.0 線性 | 0.5.1 曲線 | 0.5.1 指數 |\n|---|---|---|---|---|");
    for (nt, name, (b, pk, pp, hd)) in pools {
        let m = model_for(GAME_SILVER, nt).unwrap();
        let lin = linear_pmf(b, pk, pp, hd);
        let cons = m.consolidated * 100.0;
        let e_lin: f64 = lin.iter().enumerate().map(|(i, p)| (i + 1) as f64 * p).sum();
        println!("| {name} | {cons:.2}%（{:.1} 抽） | {:.3}%（{:.1} 抽） | {:.3}%（{:.1} 抽） | {:.3} |", 100.0 / cons, 100.0 / e_lin, e_lin, 100.0 / m.expected(), m.expected(), m.power);
    }
    println!();

    let ns = [150usize, 250, 300, 400, 600, 1000];
    for (pi, (nt, name, (b, pk, pp, hd))) in pools.iter().enumerate() {
        let m = model_for(GAME_SILVER, nt).unwrap();
        let lin = linear_pmf(*b, *pk, *pp, *hd);
        println!("## 白銀之城・{name}（真實機率＝0.5.1 校準模型）\n");
        println!("起點 A＝第一次{}之後才開始算 N 抽（紀錄起點不明，第一段丟掉）；起點 B＝從開服第一抽算 N 抽，紀錄來自官方、確定從頭開始；起點 C＝從開服算 N 抽，但紀錄起點不明（手動匯入）。\n", m.target);
        println!("| N | 起點 | 0.5.0 平均運氣 | 0.5.0 沒評價 | 0.5.1 平均運氣 | 0.5.1 沒評價 | 0.5.1 每一成（%） | 和均勻的最大差距 |\n|---|---|---|---|---|---|---|---|");
        for n in ns {
            for scen in ["A", "B", "C"] {
                let (mut old, mut new) = (Cell::default(), Cell::default());
                for _ in 0..per {
                    let hits = if scen == "A" {
                        // 先抽到第一個限定，再抽 N 抽
                        let mut pre = vec![];
                        let mut k = 0;
                        loop {
                            k += 1;
                            let h = rng.gen::<f64>() < m.hazard_at(k);
                            pre.push(h);
                            if h {
                                break;
                            }
                        }
                        pre.extend(simulate(m, n, &mut rng));
                        pre
                    } else {
                        simulate(m, n, &mut rng)
                    };
                    let src = if scen == "B" { "silver-direct" } else { "silver-manual" };
                    let recs = silver_records(nt, &hits, src);
                    let obs = silver_observations(&recs, jan1()).remove(*nt).unwrap_or_default();
                    // 0.5.0：只算完整間隔；起點不明時第一段丟掉（B 也照 0.5.0 丟掉，0.5.0 不分來源）
                    let first = hits.iter().position(|h| *h);
                    let old_iv = match first {
                        Some(f) => split(&hits[f + 1..]).0,
                        None => vec![],
                    };
                    old.push(old_luck(&lin, &old_iv));
                    // 0.5.1：觀察期間
                    let pulls: i64 = obs.windows.iter().map(|w| w.pulls()).sum();
                    if pulls < m.hard as i64 {
                        new.push(None);
                    } else {
                        let ws: Vec<_> = obs.windows.iter().filter(|w| w.pulls() > 0).collect();
                        let lens: Vec<i64> = ws.iter().map(|w| w.pulls()).collect();
                        let tails: Vec<i32> = ws.iter().map(|w| w.tail).collect();
                        let h: usize = ws.iter().map(|w| w.hits()).sum();
                        new.push(Some(tabs.luck(pi, &m.pmf, &lens, h, &tails)));
                    }
                }
                let d = new.deciles().map(|x| format!("{x:.0}")).join("／");
                println!("| {n} | {scen} | {} | {:.0}% | {} | {:.0}% | {d} | {:.1}% |", fmt(old.mean()), old.insuff_pct(), fmt(new.mean()), new.insuff_pct(), new.ks());
            }
        }
        println!();
    }

    // ───── 一之二、白銀之城：有歪（官方來源，非限定五星沒有標示）─────
    let off_rate = 0.004;
    println!("## 白銀之城・有歪（官方來源，非限定五星在紀錄上沒有標示）\n");
    println!("每一抽另有 {:.1}% 機率出非限定五星（不影響限定保底）。限定五星照官方紀錄標成 level 4；非限定五星是 level 3、沒有標示：限時劇目輪流用五位常駐角色的英文名，限時獨白用辦公室之謎（沒有常駐名單，只能靠「同池已證實官方有標示限定」判斷）。紀錄全部來自官方、確定從第一抽開始。「判斷前」＝把沒標示的五星當不明並切段（0.5.1 第一版）；「判斷後」＝本次修正。\n", off_rate * 100.0);
    println!("| 卡池 | N | 平均歪幾次 | 判斷前平均運氣 | 判斷前平均算進的抽數 | 判斷後平均運氣 | 判斷後平均算進的抽數 | 判斷後仍切段的比例 | 判斷後每一成（%） | 和均勻的最大差距 |\n|---|---|---|---|---|---|---|---|---|---|");
    let std_names = ["Rex", "Gratia", "Tinsley", "Cynthia II", "Morgane"];
    for (pi, (nt, name)) in [("limited", "限時劇目"), ("motive", "限時獨白")].iter().enumerate() {
        let m = model_for(GAME_SILVER, nt).unwrap();
        for n in ns {
            let (mut before, mut after) = (Cell::default(), Cell::default());
            let (mut offs, mut pulls_b, mut pulls_a, mut still) = (0usize, 0i64, 0i64, 0usize);
            for _ in 0..per {
                let hits = simulate(m, n, &mut rng);
                let mut recs = silver_records(nt, &hits, "silver-direct");
                for (i, r) in recs.iter_mut().enumerate() {
                    if r.tier == 3 {
                        r.item_name = if pi == 0 { "Cinderella".into() } else { "The Burning Stone Mystery".into() };
                    } else if rng.gen::<f64>() < off_rate {
                        offs += 1;
                        r.tier = 3;
                        r.item_name = if pi == 0 { std_names[i % 5].into() } else { "The Office Mystery".into() };
                    }
                }
                for (judged, cell) in [(false, &mut before), (true, &mut after)] {
                    let obs = if judged { silver_observations(&infer(&recs), jan1()) } else { silver_observations(&recs, jan1()) }.remove(*nt).unwrap_or_default();
                    let ws: Vec<_> = obs.windows.iter().filter(|w| w.pulls() > 0).collect();
                    let total: i64 = ws.iter().map(|w| w.pulls()).sum();
                    if judged {
                        pulls_a += total;
                        still += (obs.breaks > 0) as usize;
                    } else {
                        pulls_b += total;
                    }
                    if total < m.hard as i64 {
                        cell.push(None);
                    } else {
                        let lens: Vec<i64> = ws.iter().map(|w| w.pulls()).collect();
                        let tails: Vec<i32> = ws.iter().map(|w| w.tail).collect();
                        let h: usize = ws.iter().map(|w| w.hits()).sum();
                        cell.push(Some(tabs.luck(pi, &m.pmf, &lens, h, &tails)));
                    }
                }
            }
            let d = after.deciles().map(|x| format!("{x:.0}")).join("／");
            let pf = per as f64;
            println!(
                "| {name} | {n} | {:.2} | {} | {:.0} | {} | {:.0} | {:.1}% | {d} | {:.1}% |",
                offs as f64 / pf, fmt(before.mean()), pulls_b as f64 / pf, fmt(after.mean()), pulls_a as f64 / pf, still as f64 / pf * 100.0, after.ks()
            );
        }
    }
    println!();

    // ───── 二、其他遊戲（不改，只量 0.5.0 的偏差）─────
    println!("## 其他遊戲：目前算法（只算完整間隔、從第一抽算起、至少 3 次）的偏差\n");
    println!("真實機率＝程式裡各遊戲的模型（假設模型正確、紀錄從保底計數 0 開始）。右兩欄是同樣的玩家若改用白銀之城的新算法。\n");
    println!("| 遊戲・卡池 | 理論期望 | N | 目前平均運氣 | 目前沒評價 | 改新算法平均 | 改新算法沒評價 |\n|---|---|---|---|---|---|---|");
    let others = [
        (GAME_HSR, "11", "星穹鐵道・角色活動躍遷"),
        (GAME_HSR, "12", "星穹鐵道・光錐活動躍遷"),
        (GAME_ZZZ, "2", "絕區零・獨家頻段"),
        (GAME_ZZZ, "3", "絕區零・音擎頻段"),
        (GAME_GENSHIN, "301", "原神・角色活動祈願"),
        (GAME_GENSHIN, "302", "原神・武器活動祈願"),
        (GAME_WUWA, "1", "鳴潮・角色活動喚取"),
        (GAME_ENDFIELD, "E_CharacterGachaPoolType_Special", "終末地・特許尋訪"),
        (GAME_ENDFIELD, "weapon_special", "終末地・武器（單件近似）"),
        (GAME_ARKNIGHTS, "limited", "明日方舟・標準規則"),
    ];
    for (oi, (game, nt, name)) in others.iter().enumerate() {
        let m = model_for(game, nt).unwrap();
        for n in [300usize, 600, 1500, 3000] {
            let (mut cur, mut new) = (Cell::default(), Cell::default());
            let per_o = per / 2;
            for _ in 0..per_o {
                let hits = simulate(m, n, &mut rng);
                let (iv, tail) = split(&hits);
                cur.push(old_luck(&m.pmf, &iv));
                if (n as i32) < m.hard {
                    new.push(None);
                } else {
                    new.push(Some(tabs.luck(100 + oi, &m.pmf, &[n as i64], iv.len(), &[tail])));
                }
            }
            println!("| {name} | {:.1} | {n} | {} | {:.0}% | {} | {:.0}% |", m.expected(), fmt(cur.mean()), cur.insuff_pct(), fmt(new.mean()), new.insuff_pct());
        }
    }
}
