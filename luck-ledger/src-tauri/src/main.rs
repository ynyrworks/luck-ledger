// release 版不開主控台視窗
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    luck_ledger_lib::run();
}
