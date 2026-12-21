use crate::similar::normalize_stem;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Serialize, Clone)]
pub struct InstalledApp {
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub location: Option<String>,
}

#[derive(Serialize)]
pub struct AppGroup {
    pub label: String,
    pub note: String,
    pub apps: Vec<InstalledApp>,
}

#[derive(Serialize)]
pub struct AppReport {
    pub total: usize,
    pub similar: Vec<AppGroup>,
}

pub fn build_report() -> AppReport {
    let apps = list_installed();
    let total = apps.len();

    let mut by_name: HashMap<String, Vec<InstalledApp>> = HashMap::new();
    for app in &apps {
        let key = normalize_stem(&app.name);
        if key.chars().count() < 3 {
            continue;
        }
        by_name.entry(key).or_default().push(app.clone());
    }

    let mut similar: Vec<AppGroup> = Vec::new();
    for (key, mut list) in by_name {
        list.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.version.cmp(&b.version))
                .then_with(|| a.location.cmp(&b.location))
        });
        list.dedup_by(|a, b| {
            a.name == b.name && a.version == b.version && a.location == b.location
        });
        if list.len() < 2 {
            continue;
        }
        let versions: HashSet<&str> = list.iter().filter_map(|a| a.version.as_deref()).collect();
        let note = if versions.len() > 1 {
            format!("{} versi berbeda ditemukan", versions.len())
        } else {
            "Versi sama, tetapi ada lebih dari satu entri".to_string()
        };
        similar.push(AppGroup {
            label: key,
            note,
            apps: list,
        });
    }
    similar.sort_by(|a, b| a.label.cmp(&b.label));

    AppReport { total, similar }
}

#[cfg(windows)]
fn list_installed() -> Vec<InstalledApp> {
    use winreg::RegKey;
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };

    const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

    let mut out = Vec::new();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    read_key(&hklm, UNINSTALL, KEY_READ | KEY_WOW64_64KEY, &mut out);
    read_key(&hklm, UNINSTALL, KEY_READ | KEY_WOW64_32KEY, &mut out);
    read_key(&hkcu, UNINSTALL, KEY_READ, &mut out);
    out
}

#[cfg(windows)]
fn read_key(root: &winreg::RegKey, path: &str, flags: u32, out: &mut Vec<InstalledApp>) {
    let Ok(key) = root.open_subkey_with_flags(path, flags) else {
        return;
    };
    for sub in key.enum_keys().flatten() {
        let Ok(subkey) = key.open_subkey_with_flags(&sub, flags) else {
            continue;
        };
        let Ok(name) = subkey.get_value::<String, _>("DisplayName") else {
            continue;
        };
        let name = name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        // Lewati komponen sistem yang tersembunyi.
        if subkey.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1 {
            continue;
        }
        let get = |field: &str| -> Option<String> {
            subkey
                .get_value::<String, _>(field)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        out.push(InstalledApp {
            name,
            version: get("DisplayVersion"),
            publisher: get("Publisher"),
            location: get("InstallLocation"),
        });
    }
}

#[cfg(not(windows))]
fn list_installed() -> Vec<InstalledApp> {
    Vec::new()
}
