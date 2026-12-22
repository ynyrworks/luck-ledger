//! 開發用：把 Go 版資料庫（示範資料）以正式匯入流程複製進新資料夾，並可輸出統計 JSON 供與 Go 版比對。
//!   cargo run --example seed -- <go.db> <資料夾> [dump.json]
//! 只讀來源的複本；絕不要指向真實資料。

use luck_ledger_lib::{db::Store, headline, migrate, stats, trend};
use std::sync::atomic::AtomicBool;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("用法：seed <go.db> <資料夾> [dump.json]");
        std::process::exit(2);
    }
    let dir = std::path::PathBuf::from(&args[2]);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("luck_ledger.db")).unwrap();
    let rep = migrate::import_go_db(&store, std::path::Path::new(&args[1]), &AtomicBool::new(false), &|_, _| {}).unwrap();
    eprintln!("匯入：{}", serde_json::to_string(&rep).unwrap());
    if let Some(out) = args.get(3) {
        let mut res = serde_json::Map::new();
        for a in store.accounts().unwrap() {
            let recs = store.pulls(a.id, "").unwrap();
            let pools = stats::full_stats(&recs);
            // headline：綜合評價看哪個池。這一項刻意與 Go 版不同（goPool 是照 Go 版規則會選的池），比對腳本會另外列出、不算差異。
            let head = serde_json::json!({
                "pool": headline::pick(&pools).map(|p| p.name.clone()),
                "goPool": headline::go_pick(&pools).map(|p| p.name.clone()),
                "luck": headline::headline(&pools).map(|h| h.luck),
            });
            let v = serde_json::json!({"pools": pools, "trend": trend::compute_trend(&recs), "records": recs.len(), "headline": head});
            res.insert(format!("{}|{}|{}", a.game, a.uid, a.role_id), v);
        }
        std::fs::write(out, serde_json::to_vec_pretty(&res).unwrap()).unwrap();
    }
}
