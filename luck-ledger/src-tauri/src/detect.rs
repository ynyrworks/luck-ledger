//! 偵測電腦上裝了哪些遊戲：只看本機的安裝紀錄與資料夾是否存在。
//!
//! 不連線、不讀檔案內容（不碰記錄檔、快取、帳號資料），只用：
//! - 「程式和功能」的解除安裝登錄（DisplayName、InstallLocation）
//! - Epic 的安裝清單（只讀 DisplayName、InstallLocation 兩個欄位）
//! - Steam 資料庫清單（libraryfolders.vdf 裡的資料夾路徑）與 steamapps\common 底下的資料夾名稱
//! - %USERPROFILE%\AppData\LocalLow 底下各遊戲的資料夾是否存在
//!
//! 結果只用來決定側欄預設顯示哪些遊戲，不寫進資料庫、不送出去。

use crate::games::{GAME_ARKNIGHTS, GAME_ENDFIELD, GAME_GENSHIN, GAME_HSR, GAME_NTE, GAME_ORDER, GAME_PROMILIA, GAME_SILVER, GAME_WUWA, GAME_ZZZ};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// 解除安裝登錄或安裝清單裡的一筆程式。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Installed {
    pub name: String,
    pub location: String,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Detected {
    pub game: String,
    /// 怎麼找到的（介面提示用）：installed、steam、epic、locallow
    pub how: String,
    /// 找得到安裝資料夾時附上（同步時可直接帶入）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
}

struct Rule {
    game: &'static str,
    /// 程式名稱包含其中之一（不分大小寫）
    names: &'static [&'static str],
    /// 名稱包含其中之一就排除（例如「明日方舟：終末地」不算明日方舟）
    except: &'static [&'static str],
    /// Steam common 底下的資料夾名稱
    steam: &'static [&'static str],
    /// LocalLow 底下的公司\遊戲資料夾
    local_low: &'static [&'static str],
}

const RULES: &[Rule] = &[
    Rule { game: GAME_ENDFIELD, names: &["终末地", "終末地", "endfield"], except: &[], steam: &["Arknights Endfield"], local_low: &["Gryphline\\Endfield", "Hypergryph\\Endfield"] },
    Rule { game: GAME_ZZZ, names: &["绝区零", "絕區零", "zenless zone zero"], except: &[], steam: &[], local_low: &["miHoYo\\绝区零", "miHoYo\\ZenlessZoneZero"] },
    Rule {
        game: GAME_HSR,
        names: &["崩坏：星穹铁道", "崩壞：星穹鐵道", "honkai: star rail", "star rail"],
        except: &[],
        steam: &[],
        local_low: &["miHoYo\\崩坏：星穹铁道", "Cognosphere\\Star Rail"],
    },
    Rule { game: GAME_SILVER, names: &["白銀之城", "白银之城", "silver palace"], except: &[], steam: &["Silver Palace"], local_low: &[] },
    Rule { game: GAME_GENSHIN, names: &["原神", "genshin impact"], except: &[], steam: &[], local_low: &["miHoYo\\原神", "miHoYo\\Genshin Impact"] },
    Rule { game: GAME_WUWA, names: &["鸣潮", "鳴潮", "wuthering waves"], except: &[], steam: &["Wuthering Waves"], local_low: &[] },
    Rule {
        game: GAME_ARKNIGHTS,
        names: &["明日方舟", "arknights"],
        except: &["终末地", "終末地", "endfield"],
        steam: &[],
        local_low: &["Hypergryph\\Arknights", "Hypergryph\\明日方舟"],
    },
    Rule { game: GAME_NTE, names: &["异环", "異環", "neverness to everness"], except: &[], steam: &["Neverness to Everness"], local_low: &[] },
    // 藍色星原：PC 版官方啟動器（安裝程式名稱）；Steam 資料夾名稱沒有核對，不列。
    Rule { game: GAME_PROMILIA, names: &["蓝色星原", "藍色星原", "azur promilia"], except: &[], steam: &[], local_low: &[] },
];

fn name_matches(r: &Rule, name: &str) -> bool {
    let n = name.to_lowercase();
    r.names.iter().any(|k| n.contains(&k.to_lowercase())) && !r.except.iter().any(|k| n.contains(&k.to_lowercase()))
}

/// 由收集到的線索判斷；純函式，方便測試。
pub fn classify(installed: &[Installed], epic: &[Installed], steam_dirs: &[String], local_low: Option<&Path>) -> BTreeMap<String, Detected> {
    let mut out = BTreeMap::new();
    for r in RULES {
        let hit = |how: &str, path: &str| Detected { game: r.game.into(), how: how.into(), path: path.into() };
        let found = installed
            .iter()
            .find(|i| name_matches(r, &i.name))
            .map(|i| hit("installed", &i.location))
            .or_else(|| epic.iter().find(|i| name_matches(r, &i.name)).map(|i| hit("epic", &i.location)))
            .or_else(|| steam_dirs.iter().find(|d| r.steam.iter().any(|s| Path::new(d).file_name().map(|f| f.to_string_lossy().eq_ignore_ascii_case(s)).unwrap_or(false))).map(|d| hit("steam", d)))
            .or_else(|| local_low.and_then(|ll| r.local_low.iter().find(|d| ll.join(d).is_dir()).map(|_| hit("locallow", ""))));
        if let Some(d) = found {
            out.insert(r.game.to_string(), d);
        }
    }
    debug_assert!(out.keys().all(|g| GAME_ORDER.contains(&g.as_str())));
    out
}

/// Steam 的 libraryfolders.vdf：只取 "path" 欄位。
pub fn steam_libraries(vdf: &str) -> Vec<PathBuf> {
    let re = regex::Regex::new(r#""path"\s+"([^"]+)""#).unwrap();
    re.captures_iter(vdf).map(|c| PathBuf::from(c[1].replace("\\\\", "\\"))).collect()
}

fn steam_common_dirs() -> Vec<String> {
    let mut roots = vec![];
    for base in [std::env::var_os("ProgramFiles(x86)"), std::env::var_os("ProgramFiles")].into_iter().flatten() {
        let vdf = PathBuf::from(base).join("Steam").join("steamapps").join("libraryfolders.vdf");
        if let Ok(t) = std::fs::read_to_string(&vdf) {
            roots.extend(steam_libraries(&t));
        }
    }
    let mut out = vec![];
    for r in roots {
        let Ok(rd) = std::fs::read_dir(r.join("steamapps").join("common")) else { continue };
        for e in rd.flatten() {
            if e.path().is_dir() {
                out.push(e.path().to_string_lossy().into_owned());
            }
        }
    }
    out
}

fn epic_manifests() -> Vec<Installed> {
    let Some(pd) = std::env::var_os("ProgramData") else { return vec![] };
    let dir = PathBuf::from(pd).join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests");
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut out = vec![];
    for e in rd.flatten() {
        if e.path().extension().map(|x| x != "item").unwrap_or(true) {
            continue;
        }
        let Ok(b) = std::fs::read(e.path()) else { continue };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&b) else { continue };
        out.push(Installed { name: v["DisplayName"].as_str().unwrap_or("").into(), location: v["InstallLocation"].as_str().unwrap_or("").into() });
    }
    out
}

#[cfg(windows)]
fn uninstall_entries() -> Vec<Installed> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
    use winreg::RegKey;
    const PATHS: [&str; 2] = ["SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall"];
    let mut out = vec![];
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let root = RegKey::predef(hive);
        for p in PATHS {
            let Ok(k) = root.open_subkey_with_flags(p, KEY_READ) else { continue };
            for name in k.enum_keys().flatten() {
                let Ok(sub) = k.open_subkey_with_flags(&name, KEY_READ) else { continue };
                let dn: String = sub.get_value("DisplayName").unwrap_or_default();
                if dn.is_empty() {
                    continue;
                }
                let loc: String = sub.get_value("InstallLocation").unwrap_or_default();
                out.push(Installed { name: dn, location: loc });
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn uninstall_entries() -> Vec<Installed> {
    vec![]
}

/// 實際偵測（只在本機查）。
pub fn detect_all() -> BTreeMap<String, Detected> {
    let local_low = std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("AppData").join("LocalLow"));
    classify(&uninstall_entries(), &epic_manifests(), &steam_common_dirs(), local_low.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_by_name_and_folders() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("miHoYo").join("原神")).unwrap();
        let installed = vec![
            Installed { name: "明日方舟：终末地".into(), location: "D:\\Games\\Endfield".into() },
            Installed { name: "Wuthering Waves".into(), location: "E:\\WW".into() },
            Installed { name: "記事本++".into(), location: "".into() },
        ];
        let steam = vec!["F:\\SteamLibrary\\steamapps\\common\\Neverness to Everness".to_string()];
        let d = classify(&installed, &[], &steam, Some(dir.path()));
        assert_eq!(d[GAME_ENDFIELD].path, "D:\\Games\\Endfield");
        assert!(!d.contains_key(GAME_ARKNIGHTS), "終末地不算明日方舟");
        assert_eq!(d[GAME_WUWA].how, "installed");
        assert_eq!(d[GAME_NTE].how, "steam");
        assert_eq!(d[GAME_GENSHIN].how, "locallow");
        assert!(!d.contains_key(GAME_HSR));
        let d = classify(&[Installed { name: "Arknights".into(), location: "".into() }], &[], &[], None);
        assert!(d.contains_key(GAME_ARKNIGHTS));
    }

    #[test]
    fn steam_vdf_paths() {
        let v = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}";
        assert_eq!(steam_libraries(v), vec![PathBuf::from("C:\\Program Files (x86)\\Steam"), PathBuf::from("D:\\SteamLibrary")]);
    }

    /// 在這台電腦唯讀跑一次偵測（不連線）。只印出數量與方式，不印遊戲名稱與路徑。
    ///   cargo test detect_local_smoke -- --ignored --nocapture
    #[test]
    #[ignore]
    fn detect_local_smoke() {
        let d = detect_all();
        let mut how: Vec<&str> = d.values().map(|x| x.how.as_str()).collect();
        how.sort();
        println!("偵測到 {} 款；方式：{:?}", d.len(), how);
        assert!(d.keys().all(|g| crate::games::GAME_ORDER.contains(&g.as_str())));
    }
}
