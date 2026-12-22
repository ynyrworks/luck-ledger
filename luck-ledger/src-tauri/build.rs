fn main() {
    // 只把列出的 command 產生 allow 權限，搭配 capabilities/default.json 做最小權限。
    let commands: &[&str] = &include!("src/command_list.in");
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(commands))).expect("tauri build 失敗");
}
