//! 依「觀察期間」評價（白銀之城用）：從已知保底計數為 0 的起點開始，
//! 看這段期間出了幾次、最後一次之後又墊了幾抽，再和官方機率下所有可能的結果比較。
//!
//! 為什麼不用「只算完整間隔」：遊戲剛開服、抽數少的人，只有短的間隔會完成，長的還在墊，
//! 只算完整間隔就會把人評得太歐。這裡的比較對象是「同樣抽了這麼多抽的理論玩家」，
//! 還沒出的抽數也算進去，所以不論抽數多寡，理論玩家的平均運氣都是 50。
//!
//! 作法（每段觀察期間 = 起點之後連續、起點明確的一段紀錄）：
//! - 期間長 n 抽，出了 h 次，最後一次之後墊了 c 抽（沒出過就是 c = n）。
//! - 理論上 P(h, c) = P(第 h 次剛好落在第 n − c 抽) × P(一次間隔超過 c 抽)。
//! - 多段期間互相獨立，把 (h, c) 的分布疊起來（h 相加、c 相加）。
//! - 比較順序：出的次數多比較歐；次數一樣時，最後一次之後墊得越久，表示前面出得越快，比較歐。
//! - 運氣 = 理論玩家裡比你差的比例，加上和你一樣的一半（中位百分位）。中位百分位的平均
//!   在數學上剛好是 50%，不受抽數多寡影響。

use crate::rating::mean_of;

/// 一段起點明確的觀察期間：期間內完整的間隔，加上最後一次之後（或從沒出過時從起點起）墊的抽數。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub intervals: Vec<i32>,
    pub tail: i32,
}

impl Window {
    pub fn pulls(&self) -> i64 {
        self.intervals.iter().map(|v| *v as i64).sum::<i64>() + self.tail as i64
    }
    pub fn hits(&self) -> usize {
        self.intervals.len()
    }
}

/// S[c] = 一次間隔超過 c 抽的機率（c = 0..=hard）。
fn survival(pmf: &[f64]) -> Vec<f64> {
    let mut s = vec![1.0; pmf.len() + 1];
    let mut cum = 0.0;
    for (i, p) in pmf.iter().enumerate() {
        cum += p;
        s[i + 1] = (1.0 - cum).max(0.0);
    }
    s
}

/// 太長的期間改用常態近似（避免卡住畫面）；白銀之城實際上遠遠用不到。
const EXACT_PULLS: i64 = 12_000;
/// 疊加後 c 的格數上限，超過就把 c 分組（仍是同一套中位百分位，平均仍是 50）。
const MAX_C_BINS: usize = 600;

fn norm_cdf(z: f64) -> f64 {
    0.5 * libm::erfc(-z / std::f64::consts::SQRT_2)
}

/// 一段長 n 抽的期間，P(第 h 次剛好落在第 s 抽)，只回傳 s ∈ [n − cmax, n] 的部分：rows[h][n − s]。
fn hit_time_rows(pmf: &[f64], n: i64, cmax: usize) -> Vec<Vec<f64>> {
    let lo = n - cmax as i64;
    let pick = |f: &dyn Fn(i64) -> f64| (0..=cmax).map(|c| f(n - c as i64)).collect::<Vec<f64>>();
    let mut rows = vec![pick(&|s| if s == 0 { 1.0 } else { 0.0 })];
    if n == 0 {
        return rows;
    }
    if n > EXACT_PULLS {
        let mu = mean_of(pmf);
        let var: f64 = pmf.iter().enumerate().map(|(i, p)| ((i + 1) as f64 - mu).powi(2) * p).sum();
        let hmax = (n as f64 / mu * 1.5 + 50.0) as usize;
        for h in 1..=hmax {
            let (m, sd) = (h as f64 * mu, (h as f64 * var).sqrt().max(1e-9));
            if (n as f64) < m - 12.0 * sd || (lo as f64) > m + 12.0 * sd {
                rows.push(vec![0.0; cmax + 1]);
                continue;
            }
            rows.push(pick(&|s| norm_cdf((s as f64 + 0.5 - m) / sd) - norm_cdf((s as f64 - 0.5 - m) / sd)));
        }
        return rows;
    }
    let n = n as usize;
    let mut f = vec![0.0; n + 1];
    f[0] = 1.0;
    loop {
        let mut next = vec![0.0; n + 1];
        for (s, ps) in f.iter().enumerate() {
            if *ps < 1e-300 {
                continue;
            }
            for (k, pk) in pmf.iter().enumerate() {
                let t = s + k + 1;
                if t > n {
                    break;
                }
                next[t] += ps * pk;
            }
        }
        let mass: f64 = next.iter().sum();
        rows.push((0..=cmax).map(|c| next[n - c]).collect());
        if mass < 1e-15 {
            break;
        }
        f = next;
    }
    rows
}

/// 一段期間的 (h, c) 聯合分布，c 以 bw 分組：joint[h][c / bw]。
fn window_joint(pmf: &[f64], surv: &[f64], n: i64, bw: usize) -> Vec<Vec<f64>> {
    let cmax = (n.max(0) as usize).min(pmf.len().saturating_sub(1));
    let rows = hit_time_rows(pmf, n, cmax);
    rows.into_iter()
        .map(|row| {
            let mut out = vec![0.0; cmax / bw + 1];
            for (c, p) in row.into_iter().enumerate() {
                out[c / bw] += p * surv[c];
            }
            out
        })
        .collect()
}

fn convolve(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let ca = a.iter().map(|r| r.len()).max().unwrap_or(1);
    let cb = b.iter().map(|r| r.len()).max().unwrap_or(1);
    let mut out = vec![vec![0.0; ca + cb - 1]; a.len() + b.len() - 1];
    for (h1, r1) in a.iter().enumerate() {
        for (c1, p1) in r1.iter().enumerate() {
            if *p1 < 1e-18 {
                continue;
            }
            for (h2, r2) in b.iter().enumerate() {
                for (c2, p2) in r2.iter().enumerate() {
                    out[h1 + h2][c1 + c2] += p1 * p2;
                }
            }
        }
    }
    out
}

/// 觀察結果的評價。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Observed {
    /// 理論玩家中比你差的比例（相等算一半），0–100
    pub luck: f64,
    /// 理論上這幾段期間平均會出幾次
    pub expected_hits: f64,
    pub hits: usize,
    pub pulls: i64,
}

/// 幾段固定長度的期間在理論上的 (h, c) 聯合分布。長度相同時可以重複用（模擬時很多人共用一張表）。
#[derive(Clone, Debug)]
pub struct Joint {
    dist: Vec<Vec<f64>>,
    total: f64,
    bw: usize,
    cmaxes: Vec<usize>,
    pub expected_hits: f64,
}

impl Joint {
    /// lens：各段期間的抽數（0 抽的段不要傳進來）。
    pub fn new(pmf: &[f64], lens: &[i64]) -> Joint {
        let surv = survival(pmf);
        let hard1 = pmf.len().saturating_sub(1);
        let cmaxes: Vec<usize> = lens.iter().map(|n| (n.max(&0).unsigned_abs() as usize).min(hard1)).collect();
        let total_c: usize = cmaxes.iter().map(|c| c + 1).sum();
        let bw = total_c.div_ceil(MAX_C_BINS).max(1);
        let mut dist: Vec<Vec<f64>> = vec![vec![1.0]];
        let mut expected = 0.0;
        for n in lens {
            let j = window_joint(pmf, &surv, *n, bw);
            expected += j.iter().enumerate().map(|(h, r)| h as f64 * r.iter().sum::<f64>()).sum::<f64>();
            dist = convolve(&dist, &j);
        }
        let total = dist.iter().flatten().sum();
        Joint { dist, total, bw, cmaxes, expected_hits: expected }
    }

    /// 出了 hits 次、各段最後一次之後分別墊了 tails 抽時的運氣（0–100）。
    pub fn luck(&self, hits: usize, tails: &[i32]) -> f64 {
        let c_obs: usize = tails.iter().zip(&self.cmaxes).map(|(t, cmax)| (t.max(&0).unsigned_abs() as usize).min(*cmax) / self.bw).sum();
        let mut worse = 0.0;
        for (h, row) in self.dist.iter().enumerate().take(hits + 1) {
            for (c, p) in row.iter().enumerate() {
                if h < hits || c < c_obs {
                    worse += p;
                } else if c == c_obs {
                    worse += p / 2.0;
                }
            }
        }
        if self.total > 0.0 {
            (worse / self.total * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        }
    }
}

pub fn rate_windows(pmf: &[f64], windows: &[Window]) -> Observed {
    let ws: Vec<&Window> = windows.iter().filter(|w| w.pulls() > 0).collect();
    let hits: usize = ws.iter().map(|w| w.hits()).sum();
    let pulls: i64 = ws.iter().map(|w| w.pulls()).sum();
    if ws.is_empty() || pmf.is_empty() {
        return Observed { luck: 0.0, expected_hits: 0.0, hits, pulls };
    }
    let lens: Vec<i64> = ws.iter().map(|w| w.pulls()).collect();
    let tails: Vec<i32> = ws.iter().map(|w| w.tail).collect();
    let j = Joint::new(pmf, &lens);
    Observed { luck: j.luck(hits, &tails), expected_hits: j.expected_hits, hits, pulls }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geo(p: f64, hard: usize) -> Vec<f64> {
        let mut out = vec![0.0; hard];
        let mut s = 1.0;
        for (k, o) in out.iter_mut().enumerate() {
            let h = if k + 1 == hard { 1.0 } else { p };
            *o = s * h;
            s *= 1.0 - h;
        }
        out
    }

    #[test]
    fn single_window_matches_hand_count() {
        // 間隔只可能是 1 或 2（各一半）。期間 2 抽：
        // (h=2,c=0) 1/4；(h=1,c=1) 1/4（第 1 抽出、第 2 抽沒出）；(h=1,c=0) 1/2（第 2 抽才出）。
        let pmf = geo(0.5, 2);
        let w = |iv: Vec<i32>, tail| Window { intervals: iv, tail };
        let r = rate_windows(&pmf, &[w(vec![1, 1], 0)]);
        assert!((r.luck - 87.5).abs() < 1e-9, "{}", r.luck);
        let r = rate_windows(&pmf, &[w(vec![1], 1)]);
        assert!((r.luck - 62.5).abs() < 1e-9, "{}", r.luck);
        let r = rate_windows(&pmf, &[w(vec![2], 0)]);
        assert!((r.luck - 25.0).abs() < 1e-9, "{}", r.luck);
        // 理論平均次數：2×1/4 + 1×3/4
        assert!((r.expected_hits - 1.25).abs() < 1e-9);
    }

    #[test]
    fn midpercentile_averages_to_fifty_exactly() {
        // 把所有可能的結果依機率加權，平均運氣必須剛好 50（任何期間長度、任何段數）。
        let pmf = geo(0.3, 4);
        for lens in [vec![3i64], vec![7], vec![2, 5], vec![4, 4, 1]] {
            // 列舉每段的所有 (間隔序列, tail)
            fn enumerate(pmf: &[f64], n: i64) -> Vec<(f64, Window)> {
                let surv = survival(pmf);
                let mut out = vec![];
                fn rec(pmf: &[f64], surv: &[f64], left: i64, p: f64, iv: Vec<i32>, out: &mut Vec<(f64, Window)>) {
                    if (left as usize) < surv.len() {
                        out.push((p * surv[left as usize], Window { intervals: iv.clone(), tail: left as i32 }));
                    }
                    for (k, pk) in pmf.iter().enumerate() {
                        let k = k as i64 + 1;
                        if k <= left && *pk > 0.0 {
                            let mut v = iv.clone();
                            v.push(k as i32);
                            rec(pmf, surv, left - k, p * pk, v, out);
                        }
                    }
                }
                rec(pmf, &surv, n, 1.0, vec![], &mut out);
                out
            }
            let per: Vec<Vec<(f64, Window)>> = lens.iter().map(|n| enumerate(&pmf, *n)).collect();
            let mut combos: Vec<(f64, Vec<Window>)> = vec![(1.0, vec![])];
            for opts in &per {
                let mut next = vec![];
                for (p, ws) in &combos {
                    for (q, w) in opts {
                        let mut v = ws.clone();
                        v.push(w.clone());
                        next.push((p * q, v));
                    }
                }
                combos = next;
            }
            let tp: f64 = combos.iter().map(|c| c.0).sum();
            assert!((tp - 1.0).abs() < 1e-9, "{tp}");
            let mean: f64 = combos.iter().map(|(p, ws)| p * rate_windows(&pmf, ws).luck).sum();
            assert!((mean - 50.0).abs() < 1e-9, "{lens:?} {mean}");
        }
    }

    #[test]
    fn no_hit_is_half_the_survival() {
        let pmf = geo(0.01, 100);
        let r = rate_windows(&pmf, &[Window { intervals: vec![], tail: 30 }]);
        let s30 = 0.99f64.powi(30);
        assert!((r.luck - 50.0 * s30).abs() < 1e-9);
        assert_eq!((r.hits, r.pulls), (0, 30));
        assert!(rate_windows(&pmf, &[]).luck == 0.0);
    }

    #[test]
    fn long_windows_use_the_approximation_without_hanging() {
        let pmf = geo(0.02, 90);
        let w = Window { intervals: vec![50; 400], tail: 10 };
        let r = rate_windows(&pmf, &[w]);
        assert!(r.luck > 0.0 && r.luck < 100.0, "{}", r.luck);
        assert!((r.expected_hits - 20010.0 / mean_of(&pmf)).abs() < 5.0, "{}", r.expected_hits);
    }
}
