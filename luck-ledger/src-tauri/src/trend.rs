//! 抽卡趨勢：依月、依日彙總各星級抽數。
//! 時間優先用紀錄原文（伺服器顯示時間，不換算時區）；原文是時間戳時才用本機時區換算。

use crate::record::{parse_time_ms, Record};
use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct TrendBucket {
    pub key: String,
    pub total: i32,
    pub t3: i32,
    pub t2: i32,
    pub t1: i32,
    pub t0: i32,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Trend {
    pub months: Vec<TrendBucket>,
    pub days: Vec<TrendBucket>,
    pub unknown: i32,
}

const DT_LAYOUTS: [&str; 5] = ["%Y-%m-%d %H:%M:%S", "%Y/%m/%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S", "%Y-%-m-%-d %H:%M:%S", "%Y/%-m/%-d %H:%M:%S"];

/// YYYY-MM-DD；無法判定回傳空字串。
pub fn record_day(r: &Record) -> String {
    let raw = r.gacha_ts.trim();
    if raw.chars().count() >= 8 {
        for l in DT_LAYOUTS {
            if let Ok(t) = NaiveDateTime::parse_from_str(raw, l) {
                return t.format("%Y-%m-%d").to_string();
            }
        }
        if raw.len() == 10 {
            if let Ok(d) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
                return d.format("%Y-%m-%d").to_string();
            }
        }
    }
    let ms = if r.time_ms != 0 { r.time_ms } else { parse_time_ms(raw) };
    if ms <= 0 {
        return String::new();
    }
    match Local.timestamp_millis_opt(ms).single() {
        Some(t) => t.format("%Y-%m-%d").to_string(),
        None => String::new(),
    }
}

pub fn compute_trend(recs: &[Record]) -> Trend {
    let mut months: BTreeMap<String, TrendBucket> = BTreeMap::new();
    let mut days: BTreeMap<String, TrendBucket> = BTreeMap::new();
    let mut tr = Trend::default();
    fn add(m: &mut BTreeMap<String, TrendBucket>, key: &str, tier: i32) {
        let b = m.entry(key.to_string()).or_insert_with(|| TrendBucket { key: key.to_string(), ..Default::default() });
        b.total += 1;
        match tier {
            3 => b.t3 += 1,
            2 => b.t2 += 1,
            1 => b.t1 += 1,
            _ => b.t0 += 1,
        }
    }
    for r in recs {
        if r.gift {
            continue;
        }
        let d = record_day(r);
        if d.is_empty() {
            tr.unknown += 1;
            continue;
        }
        add(&mut days, &d, r.tier);
        add(&mut months, &d[..7], r.tier);
    }
    tr.months = months.into_values().collect();
    tr.days = days.into_values().collect();
    tr
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_months() {
        let mk = |ts: &str, tier: i32| Record { gacha_ts: ts.into(), tier, ..Default::default() };
        let t = compute_trend(&[mk("2026-01-02 10:00:00", 3), mk("2026/1/3 10:00:00", 1), mk("", 2), mk("2026-02-01", 2)]);
        assert_eq!(t.unknown, 1);
        assert_eq!(t.days.len(), 3);
        assert_eq!(t.months.len(), 2);
        assert_eq!(t.months[0].t3, 1);
        assert_eq!(t.months[0].t1, 1);
    }
}
