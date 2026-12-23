//! 開發用：把假資料（JSON）寫進測試資料夾的資料庫，給截圖與退版測試用。
//!   cargo run --example demo -- <demo.json> <資料夾>
//! JSON 由 scratch 的 tools/gen_demo.cjs 產生：[{game, uid, server?, rows:[{native_type, pool_id, record_id, item_id, name, item_type, time_raw, time_ms, rank}]}]
//! 也可以是 {"apurl": "<AP-Url records.json 的路徑>"}：用正式的匯入程式匯入（藍色星原）。
//! 絕不要指向真實資料夾。

use luck_ledger_lib::{db::Store, record::ImportRow};
use serde_json::Value;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("用法：demo <demo.json> <資料夾>");
        std::process::exit(2);
    }
    let dir = std::path::PathBuf::from(&args[2]);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("luck_ledger.db")).unwrap();
    let games: Vec<Value> = serde_json::from_slice(&std::fs::read(&args[1]).unwrap()).unwrap();
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    for g in games {
        if let Some(p) = g["apurl"].as_str() {
            let (r, notes) = luck_ledger_lib::imports::import_apurl(&store, std::path::Path::new(p)).unwrap();
            eprintln!("AP-Url：新增 {:?}，略過 {:?}；{}", r.added, r.skipped, notes.join(" / "));
            continue;
        }
        let game = s(&g["game"]);
        let uid = s(&g["uid"]);
        let acc = match g["server"].as_str() {
            Some(sv) => store.ensure_server_account(&game, sv, &uid).unwrap(),
            None => store.ensure_account(&game, &uid).unwrap(),
        };
        let rows: Vec<ImportRow> = g["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| ImportRow {
                game: game.clone(),
                uid: uid.clone(),
                native_type: s(&r["native_type"]),
                pool_id: s(&r["pool_id"]),
                record_id: s(&r["record_id"]),
                item_id: s(&r["item_id"]),
                name: s(&r["name"]),
                item_type: s(&r["item_type"]),
                lang: "zh-tw".into(),
                time_raw: s(&r["time_raw"]),
                time_ms: r["time_ms"].as_i64().unwrap_or(0),
                rank: r["rank"].as_i64().unwrap_or(0) as i32,
                count: 1,
                raw: String::new(),
            })
            .collect();
        let n = store.insert_sync_rows(acc, &game, &rows, "demo").unwrap();
        if game != "nte" {
            store.touch_sync(acc).unwrap();
        }
        eprintln!("{game}：新增 {n} 筆");
    }
}
