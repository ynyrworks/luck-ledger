//! 白銀之城「一鍵本機取得入口字串」命令列。
//! 細節見 lib.rs 與各模組說明。成功時 stdout 只有一行完整字串，隨即清零記憶體。

use std::process::ExitCode;

fn main() -> ExitCode {
    silver_oneclick::pipeline::run_cli(std::env::args().skip(1).collect())
}
