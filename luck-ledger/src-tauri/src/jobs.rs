//! 長工作（同步、讀取、下載、匯入）：在背景執行緒跑，進度以事件 "job" 送到前端，可取消。
//! 會寫入紀錄的工作（圖片下載以外）一次只跑一個，後到的排隊等；程式更新進行中則一律不開始。

use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// 背景工作回報進度的介面（測試可用 NullReporter）。
pub trait Reporter: Send + Sync {
    fn stage(&self, s: &str);
    fn progress(&self, done: i64, total: i64);
    fn warn(&self, s: &str);
    fn added(&self, n: i64);
    fn cancelled(&self) -> bool;
}

#[derive(Default)]
pub struct NullReporter {
    pub cancel: AtomicBool,
    pub log: Mutex<Vec<String>>,
}

impl Reporter for NullReporter {
    fn stage(&self, s: &str) {
        self.log.lock().unwrap().push(s.to_string());
    }
    fn progress(&self, _: i64, _: i64) {}
    fn warn(&self, s: &str) {
        self.log.lock().unwrap().push(format!("warn:{s}"));
    }
    fn added(&self, _: i64) {}
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct JobState {
    pub id: u64,
    pub kind: String,
    pub title: String,
    pub game: String,
    pub account_id: i64,
    pub stage: String,
    pub done: i64,
    pub total: i64,
    pub added: i64,
    pub running: bool,
    pub cancelled: bool,
    pub error: String,
    pub warnings: Vec<String>,
    pub result: serde_json::Value,
}

type Emit = Arc<dyn Fn(&JobState) + Send + Sync>;

pub struct JobCtx {
    state: Arc<Mutex<JobState>>,
    cancel: Arc<AtomicBool>,
    emit: Emit,
}

impl JobCtx {
    fn update(&self, f: impl FnOnce(&mut JobState)) {
        let snap = {
            let mut s = self.state.lock().unwrap();
            f(&mut s);
            s.clone()
        };
        (self.emit)(&snap);
    }
}

impl Reporter for JobCtx {
    fn stage(&self, s: &str) {
        self.update(|st| st.stage = s.to_string());
    }
    fn progress(&self, done: i64, total: i64) {
        self.update(|st| {
            st.done = done;
            st.total = total;
        });
    }
    fn warn(&self, s: &str) {
        self.update(|st| st.warnings.push(s.to_string()));
    }
    fn added(&self, n: i64) {
        self.update(|st| st.added = n);
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// 寫入閘門：同一時間只有一個寫入工作；程式更新時關閉。
#[derive(Default)]
struct GateState {
    writing: bool,
    /// 已經登記、還沒輪到的寫入工作數。前後兩個工作交接的空檔也要算「有寫入」，更新才不會插隊。
    queued: usize,
    updating: bool,
}

#[derive(Default)]
pub struct WriteGate {
    m: Mutex<GateState>,
    cv: Condvar,
}

pub const ERR_UPDATING: &str = "程式正在更新，完成後會自動重新開啟";
pub const ERR_BUSY_WRITING: &str = "有更新、匯入或讀取正在進行，完成後再更新程式";

impl WriteGate {
    /// 登記一個要排隊的寫入工作；程式正在更新就拒絕。登記後一定要呼叫 enter（或 unreserve）。
    fn reserve(&self) -> Result<(), String> {
        let mut g = self.m.lock().unwrap();
        if g.updating {
            return Err(ERR_UPDATING.into());
        }
        g.queued += 1;
        Ok(())
    }

    fn unreserve(&self) {
        let mut g = self.m.lock().unwrap();
        g.queued = g.queued.saturating_sub(1);
    }

    /// 已登記的工作等到可以寫入（每 150ms 看一次是否取消）。等待中回報一次階段文字。
    fn enter(&self, cancelled: &dyn Fn() -> bool, waiting: &dyn Fn()) -> Result<(), String> {
        let mut g = self.m.lock().unwrap();
        let mut told = false;
        loop {
            if g.updating {
                g.queued = g.queued.saturating_sub(1);
                return Err(ERR_UPDATING.into());
            }
            if !g.writing {
                g.queued = g.queued.saturating_sub(1);
                g.writing = true;
                return Ok(());
            }
            if cancelled() {
                g.queued = g.queued.saturating_sub(1);
                return Err("已取消".into());
            }
            if !told {
                told = true;
                drop(g);
                waiting();
                g = self.m.lock().unwrap();
                continue;
            }
            g = self.cv.wait_timeout(g, Duration::from_millis(150)).unwrap().0;
        }
    }

    fn leave(&self) {
        self.m.lock().unwrap().writing = false;
        self.cv.notify_all();
    }

    /// 程式更新開始：有寫入工作在跑或排隊就拒絕；成功後新的寫入工作一律不開始，直到 end_update。
    pub fn begin_update(&self) -> Result<(), String> {
        let mut g = self.m.lock().unwrap();
        if g.writing || g.queued > 0 {
            return Err(ERR_BUSY_WRITING.into());
        }
        g.updating = true;
        Ok(())
    }

    pub fn end_update(&self) {
        self.m.lock().unwrap().updating = false;
        self.cv.notify_all();
    }

    pub fn updating(&self) -> bool {
        self.m.lock().unwrap().updating
    }
}

/// 圖片下載只寫圖片快取，不算寫入紀錄。
pub fn writes_records(kind: &str) -> bool {
    !kind.starts_with("icons")
}

pub struct JobManager {
    next: AtomicU64,
    jobs: Mutex<HashMap<u64, (Arc<Mutex<JobState>>, Arc<AtomicBool>)>>,
    emit: Emit,
    pub gate: Arc<WriteGate>,
}

impl JobManager {
    pub fn new(emit: impl Fn(&JobState) + Send + Sync + 'static) -> JobManager {
        JobManager { next: AtomicU64::new(1), jobs: Mutex::new(HashMap::new()), emit: Arc::new(emit), gate: Arc::new(WriteGate::default()) }
    }

    /// 有沒有正在跑（或排隊）的寫入工作
    pub fn writing(&self) -> bool {
        self.jobs.lock().unwrap().values().any(|(s, _)| {
            let s = s.lock().unwrap();
            s.running && writes_records(&s.kind)
        })
    }

    /// 同一種工作（kind + key）同時只能有一個。
    pub fn start(
        &self,
        kind: &str,
        title: &str,
        game: &str,
        account_id: i64,
        work: impl FnOnce(&JobCtx) -> Result<serde_json::Value, String> + Send + 'static,
    ) -> Result<u64, String> {
        let writes = writes_records(kind);
        if writes && self.gate.updating() {
            return Err(ERR_UPDATING.into());
        }
        {
            let jobs = self.jobs.lock().unwrap();
            for (st, _) in jobs.values() {
                let s = st.lock().unwrap();
                if s.running && s.kind == kind && s.account_id == account_id && s.game == game {
                    return Err("同樣的工作正在進行中".into());
                }
            }
        }
        if writes {
            self.gate.reserve()?;
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let state = Arc::new(Mutex::new(JobState {
            id,
            kind: kind.into(),
            title: title.into(),
            game: game.into(),
            account_id,
            stage: "準備中…".into(),
            running: true,
            result: serde_json::Value::Null,
            ..Default::default()
        }));
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.lock().unwrap().insert(id, (state.clone(), cancel.clone()));
        let ctx = JobCtx { state: state.clone(), cancel: cancel.clone(), emit: self.emit.clone() };
        (self.emit)(&state.lock().unwrap().clone());
        let gate = self.gate.clone();
        std::thread::Builder::new()
            .name(format!("job-{kind}"))
            .spawn(move || {
                let entered = if writes { gate.enter(&|| ctx.cancelled(), &|| ctx.stage("等待其他更新或匯入完成…")) } else { Ok(()) };
                let res = match entered {
                    Ok(()) => {
                        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&ctx)));
                        if writes {
                            gate.leave();
                        }
                        r
                    }
                    Err(e) => Ok(Err(e)),
                };
                let cancelled = ctx.cancelled();
                ctx.update(|st| {
                    st.running = false;
                    st.cancelled = cancelled;
                    match res {
                        Ok(Ok(v)) => {
                            st.result = v;
                            st.stage = if cancelled { "已取消".into() } else { "完成".into() };
                        }
                        Ok(Err(e)) => {
                            st.error = e;
                            st.stage = if cancelled { "已取消".into() } else { "失敗".into() };
                        }
                        Err(_) => {
                            st.error = "內部錯誤，工作已中止".into();
                            st.stage = "失敗".into();
                        }
                    }
                });
            })
            .map_err(|_| {
                if writes {
                    self.gate.unreserve();
                }
                "無法啟動背景工作".to_string()
            })?;
        Ok(id)
    }

    pub fn cancel(&self, id: u64) -> bool {
        if let Some((_, c)) = self.jobs.lock().unwrap().get(&id) {
            c.store(true, Ordering::SeqCst);
            return true;
        }
        false
    }

    pub fn list(&self) -> Vec<JobState> {
        let jobs = self.jobs.lock().unwrap();
        let mut v: Vec<JobState> = jobs.values().map(|(s, _)| s.lock().unwrap().clone()).collect();
        v.sort_by_key(|j| j.id);
        v
    }

    /// 清掉已結束的工作紀錄
    pub fn dismiss(&self, id: u64) {
        let mut jobs = self.jobs.lock().unwrap();
        if jobs.get(&id).map(|(s, _)| !s.lock().unwrap().running).unwrap_or(false) {
            jobs.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_reports_and_cancels() {
        let seen = Arc::new(Mutex::new(vec![]));
        let s2 = seen.clone();
        let m = JobManager::new(move |j| s2.lock().unwrap().push(j.clone()));
        let id = m
            .start("t", "測試", "g", 1, |ctx| {
                ctx.stage("一");
                for _ in 0..200 {
                    if ctx.cancelled() {
                        return Err("已取消".into());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Ok(serde_json::json!({"ok": true}))
            })
            .unwrap();
        assert!(m.start("t", "測試", "g", 1, |_| Ok(serde_json::Value::Null)).is_err(), "同種工作不可重複");
        assert!(m.cancel(id));
        for _ in 0..200 {
            if !m.list()[0].running {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let j = &m.list()[0];
        assert!(!j.running && j.cancelled);
        assert!(seen.lock().unwrap().iter().any(|j| j.stage == "一"));
    }

    #[test]
    fn writes_run_one_at_a_time_and_update_blocks_them() {
        let m = JobManager::new(|_| {});
        let active = Arc::new(std::sync::atomic::AtomicI32::new(0));
        let peak = Arc::new(std::sync::atomic::AtomicI32::new(0));
        let done = Arc::new(std::sync::atomic::AtomicI32::new(0));
        // 檢查完才放行，不靠時間長短（電腦很忙時，三個工作可能在檢查前就做完）
        let checked = Arc::new(AtomicBool::new(false));
        for g in ["a", "b", "c"] {
            let (a, p, d, go) = (active.clone(), peak.clone(), done.clone(), checked.clone());
            m.start("sync", "t", g, 1, move |_| {
                let n = a.fetch_add(1, Ordering::SeqCst) + 1;
                p.fetch_max(n, Ordering::SeqCst);
                while !go.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                std::thread::sleep(Duration::from_millis(20));
                a.fetch_sub(1, Ordering::SeqCst);
                d.fetch_add(1, Ordering::SeqCst);
                Ok(serde_json::Value::Null)
            })
            .unwrap();
        }
        // 圖片下載不受限
        m.start("icons", "t", "", 0, |_| Ok(serde_json::Value::Null)).unwrap();
        // 工作一登記就算有寫入，執行緒還沒排到、或前後兩個工作交接時也一樣
        let refused = m.gate.begin_update().is_err();
        checked.store(true, Ordering::SeqCst);
        assert!(refused, "寫入進行中不可開始更新程式");
        for _ in 0..1000 {
            if !m.writing() {
                break;
            }
            // 三個都做完之前，更新不能插隊（包括前後兩個工作交接的空檔）
            if m.gate.begin_update().is_ok() {
                assert_eq!(done.load(Ordering::SeqCst), 3, "還有寫入工作時不可開始更新程式");
                m.gate.end_update();
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!m.writing());
        assert_eq!(peak.load(Ordering::SeqCst), 1, "寫入工作要一個接一個");
        m.gate.begin_update().unwrap();
        assert_eq!(m.start("import", "t", "", 0, |_| Ok(serde_json::Value::Null)).unwrap_err(), ERR_UPDATING);
        m.gate.end_update();
        assert!(m.start("import", "t", "", 0, |_| Ok(serde_json::Value::Null)).is_ok());
    }
}
