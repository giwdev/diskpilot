use crate::logs;
use crate::util::path_to_string;
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use walkdir::WalkDir;

#[derive(Serialize, Clone)]
pub struct CleanCategory {
    pub id: String,
    pub label: String,
    pub roots: Vec<String>,
    pub accessible: bool,
    pub file_count: usize,
    pub total_bytes: u64,
    pub sample: Vec<String>,
}

#[derive(Serialize)]
pub struct CleanReport {
    pub older_than_days: u64,
    pub applied: bool,
    pub categories: Vec<CleanCategory>,
    pub total_files: usize,
    pub total_bytes: u64,
    pub moved_files: usize,
    pub moved_bytes: u64,
    pub failed_files: usize,
    pub log_path: Option<String>,
}

struct Spec {
    id: &'static str,
    label: &'static str,
    roots: Vec<PathBuf>,
    prefixes: &'static [&'static str],
}

const MAX_SAMPLE: usize = 3;

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

/// Cari cache di tiap profil browser. Contoh: ...\User Data\Default\Cache
fn profile_subdirs(base: &Path, subs: &[&str]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(base) else {
        return out;
    };
    let mut profiles: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.path())
        .collect();
    profiles.sort();
    for profile in profiles {
        for sub in subs {
            let p = profile.join(sub);
            if p.is_dir() {
                out.push(p);
            }
        }
    }
    out
}

fn build_specs() -> Vec<Spec> {
    let local = env_path("LOCALAPPDATA");
    let system_root = env_path("SystemRoot").unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let program_data = env_path("ProgramData").unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    let mut specs: Vec<Spec> = Vec::new();

    // Temp pengguna dan temp Windows.
    let user_temp = env_path("TEMP").or_else(|| local.as_ref().map(|l| l.join("Temp")));
    specs.push(Spec {
        id: "temp-user",
        label: "Temp pengguna",
        roots: user_temp.into_iter().filter(|p| p.is_dir()).collect(),
        prefixes: &[],
    });
    let win_temp = system_root.join("Temp");
    specs.push(Spec {
        id: "temp-windows",
        label: "Temp Windows",
        roots: if win_temp.is_dir() {
            vec![win_temp]
        } else {
            Vec::new()
        },
        prefixes: &[],
    });

    if let Some(local) = &local {
        specs.push(Spec {
            id: "chrome",
            label: "Cache Chrome",
            roots: profile_subdirs(
                &local.join(r"Google\Chrome\User Data"),
                &["Cache", "Code Cache", "GPUCache"],
            ),
            prefixes: &[],
        });
        specs.push(Spec {
            id: "edge",
            label: "Cache Edge",
            roots: profile_subdirs(
                &local.join(r"Microsoft\Edge\User Data"),
                &["Cache", "Code Cache", "GPUCache"],
            ),
            prefixes: &[],
        });
        specs.push(Spec {
            id: "firefox",
            label: "Cache Firefox",
            roots: profile_subdirs(&local.join(r"Mozilla\Firefox\Profiles"), &["cache2"]),
            prefixes: &[],
        });
        let crash = local.join("CrashDumps");
        specs.push(Spec {
            id: "crashdump",
            label: "Crash dump",
            roots: if crash.is_dir() {
                vec![crash]
            } else {
                Vec::new()
            },
            prefixes: &[],
        });
        let explorer = local.join(r"Microsoft\Windows\Explorer");
        specs.push(Spec {
            id: "thumbnail",
            label: "Cache thumbnail",
            roots: if explorer.is_dir() {
                vec![explorer]
            } else {
                Vec::new()
            },
            prefixes: &["thumbcache_", "iconcache_"],
        });
    }

    // Cache Windows Update.
    let wu = system_root.join(r"SoftwareDistribution\Download");
    specs.push(Spec {
        id: "windows-update",
        label: "Cache Windows Update",
        roots: if wu.is_dir() { vec![wu] } else { Vec::new() },
        prefixes: &[],
    });

    // Laporan error Windows (WER).
    let mut wer = Vec::new();
    let wer_bases = [
        local.as_ref().map(|l| l.join(r"Microsoft\Windows\WER")),
        Some(program_data.join(r"Microsoft\Windows\WER")),
    ];
    for base in wer_bases.into_iter().flatten() {
        for sub in ["ReportArchive", "ReportQueue"] {
            let p = base.join(sub);
            if p.is_dir() {
                wer.push(p);
            }
        }
    }
    specs.push(Spec {
        id: "wer",
        label: "Laporan error Windows",
        roots: wer,
        prefixes: &[],
    });

    specs
}

/// Pindai lokasi cache/temp. Jika `apply` false, hanya lapor.
/// Jika `apply` true, file dikirim ke Recycle Bin.
pub fn run(older_than_days: u64, apply: bool, only: Option<&str>) -> CleanReport {
    let only_ids: Option<HashSet<String>> = only.map(|text| {
        text.split(',')
            .map(|part| part.trim().to_lowercase())
            .filter(|part| !part.is_empty())
            .collect()
    });
    let older_than = Duration::from_secs(older_than_days.saturating_mul(86_400));
    let now = SystemTime::now();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut categories: Vec<CleanCategory> = Vec::new();
    let mut items: Vec<(usize, PathBuf, u64)> = Vec::new();

    for spec in build_specs() {
        if let Some(ids) = &only_ids
            && !ids.contains(spec.id)
        {
            continue;
        }
        let mut cat = CleanCategory {
            id: spec.id.to_string(),
            label: spec.label.to_string(),
            roots: spec.roots.iter().map(|p| path_to_string(p)).collect(),
            accessible: false,
            file_count: 0,
            total_bytes: 0,
            sample: Vec::new(),
        };
        for root in &spec.roots {
            if std::fs::read_dir(root).is_ok() {
                cat.accessible = true;
            }
            for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
                let ft = entry.file_type();
                if ft.is_symlink() || !ft.is_file() {
                    continue;
                }
                if !spec.prefixes.is_empty() {
                    let name = entry.file_name().to_string_lossy().to_lowercase();
                    if !spec.prefixes.iter().any(|p| name.starts_with(p)) {
                        continue;
                    }
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                let age = now.duration_since(modified).unwrap_or_default();
                if age < older_than {
                    continue;
                }
                let path = entry.path().to_path_buf();
                if !seen.insert(path.clone()) {
                    continue;
                }
                let size = meta.len();
                cat.file_count += 1;
                cat.total_bytes += size;
                if cat.sample.len() < MAX_SAMPLE {
                    cat.sample.push(path_to_string(&path));
                }
                items.push((categories.len(), path, size));
            }
        }
        categories.push(cat);
    }

    let total_files: usize = categories.iter().map(|c| c.file_count).sum();
    let total_bytes: u64 = categories.iter().map(|c| c.total_bytes).sum();
    let mut moved_files = 0usize;
    let mut moved_bytes = 0u64;
    let mut failed_files = 0usize;
    let mut log_path: Option<String> = None;

    if apply && !items.is_empty() {
        let mut moved: Vec<serde_json::Value> = Vec::new();
        for (cat_index, path, size) in &items {
            match trash::delete(path) {
                Ok(()) => {
                    moved_files += 1;
                    moved_bytes += size;
                    moved.push(serde_json::json!({
                        "path": path_to_string(path),
                        "size": size,
                        "category": categories[*cat_index].id,
                    }));
                }
                Err(_) => failed_files += 1,
            }
        }
        if !moved.is_empty() {
            let log = serde_json::json!({
                "kind": "clean",
                "created_unix": logs::unix_now(),
                "older_than_days": older_than_days,
                "moved_files": moved_files,
                "moved_bytes": moved_bytes,
                "files": moved,
            });
            if let Some(p) = logs::write_log("clean", &log) {
                log_path = Some(path_to_string(&p));
            }
        }
    }

    CleanReport {
        older_than_days,
        applied: apply,
        categories,
        total_files,
        total_bytes,
        moved_files,
        moved_bytes,
        failed_files,
        log_path,
    }
}
