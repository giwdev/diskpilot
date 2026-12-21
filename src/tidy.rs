use crate::logs;
use crate::util::{clean_path_string, path_to_string};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
pub struct PlannedMove {
    pub from: String,
    pub to: String,
    pub folder: String,
    pub size: u64,
}

#[derive(Serialize)]
pub struct TidyCategory {
    pub folder: String,
    pub file_count: usize,
    pub total_bytes: u64,
}

#[derive(Serialize)]
pub struct TidyPlan {
    pub folder: String,
    pub applied: bool,
    pub moves: Vec<PlannedMove>,
    pub by_category: Vec<TidyCategory>,
    pub skipped_hidden: usize,
    pub skipped_subfolders: usize,
    pub done_count: usize,
    pub failed_count: usize,
    pub log_path: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct MoveRecord {
    pub from: String,
    pub to: String,
}

#[derive(Serialize, Deserialize)]
pub struct TidyLog {
    pub kind: String,
    pub created_unix: u64,
    pub folder: String,
    pub moves: Vec<MoveRecord>,
}

#[derive(Serialize)]
pub struct UndoReport {
    pub log_path: String,
    pub kind: String,
    pub message: String,
    pub restored: usize,
    pub skipped: usize,
    pub failed: usize,
}

/// Tentukan subfolder tujuan dari ekstensi file.
pub fn category_for(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "doc" | "docx" | "pdf" | "txt" | "md" | "rtf" | "odt" | "xls" | "xlsx" | "csv" | "ppt"
        | "pptx" | "ods" | "odp" => "Dokumen",
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "svg" | "heic" | "ico" | "tif"
        | "tiff" | "psd" => "Gambar",
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "flv" | "m4v" | "mpg" | "mpeg" => "Video",
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "opus" => "Musik",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "tgz" | "iso" => "Arsip",
        "exe" | "msi" | "msix" | "appx" => "Installer",
        "rs" | "py" | "js" | "ts" | "json" | "xml" | "yaml" | "yml" | "toml" | "html" | "css"
        | "sql" | "sh" | "bat" | "cmd" | "ps1" | "c" | "cpp" | "h" | "java" | "go" | "php" => {
            "Kode"
        }
        _ => "Lainnya",
    }
}

fn norm_path(path: &Path) -> String {
    let forward = path.to_string_lossy().replace('/', "\\").to_lowercase();
    let clean = clean_path_string(&forward);
    clean.trim_end_matches('\\').to_string()
}

fn env_norm(var: &str) -> Option<String> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| norm_path(&p))
}

/// Folder sistem yang tidak boleh dirapikan otomatis.
fn protected_reason(folder: &Path) -> Option<String> {
    let f = norm_path(folder);
    if f.len() <= 3 && f.ends_with(':') {
        return Some("akar drive".to_string());
    }
    let system_root = env_norm("SystemRoot").unwrap_or_else(|| r"c:\windows".to_string());
    let strict: [(&str, Option<String>); 6] = [
        ("Windows", Some(system_root)),
        (
            "Program Files",
            Some(env_norm("ProgramFiles").unwrap_or_else(|| r"c:\program files".to_string())),
        ),
        (
            "Program Files (x86)",
            Some(
                env_norm("ProgramFiles(x86)")
                    .unwrap_or_else(|| r"c:\program files (x86)".to_string()),
            ),
        ),
        (
            "ProgramData",
            Some(env_norm("ProgramData").unwrap_or_else(|| r"c:\programdata".to_string())),
        ),
        ("AppData", env_norm("APPDATA")),
        ("AppData Local", env_norm("LOCALAPPDATA")),
    ];
    for (label, root) in strict {
        let Some(root) = root else { continue };
        if root.is_empty() {
            continue;
        }
        if f == root || f.starts_with(&format!("{}\\", root)) {
            return Some(label.to_string());
        }
    }
    if let Some(home) = env_norm("USERPROFILE")
        && f == home
    {
        return Some("folder pengguna utama".to_string());
    }
    None
}

#[cfg(windows)]
fn is_hidden_or_system(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    let attrs = meta.file_attributes();
    attrs & 0x2 != 0 || attrs & 0x4 != 0
}

#[cfg(not(windows))]
fn is_hidden_or_system(_meta: &std::fs::Metadata) -> bool {
    false
}

fn exists_or_reserved(path: &Path, reserved: &HashSet<PathBuf>) -> bool {
    reserved.contains(path) || std::fs::symlink_metadata(path).is_ok()
}

fn unique_dest(dest_dir: &Path, name: &OsStr, reserved: &mut HashSet<PathBuf>) -> PathBuf {
    let candidate = dest_dir.join(name);
    if !exists_or_reserved(&candidate, reserved) {
        reserved.insert(candidate.clone());
        return candidate;
    }
    let name_str = name.to_string_lossy();
    let (stem, ext) = match name_str.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() => (s.to_string(), Some(e.to_string())),
        _ => (name_str.to_string(), None),
    };
    let mut n = 1u32;
    loop {
        let file = match &ext {
            Some(e) => format!("{} ({}).{}", stem, n, e),
            None => format!("{} ({})", stem, n),
        };
        let candidate = dest_dir.join(&file);
        if !exists_or_reserved(&candidate, reserved) {
            reserved.insert(candidate.clone());
            return candidate;
        }
        n += 1;
    }
}

fn build_plan(
    folder: String,
    applied: bool,
    raw: Vec<(String, PathBuf, PathBuf, u64)>,
    skipped_hidden: usize,
    skipped_subfolders: usize,
) -> TidyPlan {
    let mut by_cat: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    let mut moves = Vec::with_capacity(raw.len());
    for (folder_name, from, to, size) in raw {
        let entry = by_cat.entry(folder_name.clone()).or_insert((0, 0));
        entry.0 += 1;
        entry.1 += size;
        moves.push(PlannedMove {
            from: path_to_string(&from),
            to: path_to_string(&to),
            folder: folder_name,
            size,
        });
    }
    let by_category = by_cat
        .into_iter()
        .map(|(folder, (file_count, total_bytes))| TidyCategory {
            folder,
            file_count,
            total_bytes,
        })
        .collect();
    TidyPlan {
        folder,
        applied,
        moves,
        by_category,
        skipped_hidden,
        skipped_subfolders,
        done_count: 0,
        failed_count: 0,
        log_path: None,
    }
}

/// Buat rencana perapian untuk file di tingkat atas folder. Tidak memindahkan apa pun.
pub fn plan(folder: &Path) -> Result<TidyPlan, String> {
    if !folder.exists() {
        return Err(format!("Folder tidak ditemukan: {}", folder.display()));
    }
    let canonical = folder
        .canonicalize()
        .map_err(|e| format!("Tidak bisa membuka folder: {}", e))?;
    if !canonical.is_dir() {
        return Err(format!("Bukan folder: {}", folder.display()));
    }
    if let Some(reason) = protected_reason(&canonical) {
        return Err(format!(
            "Folder dilindungi ({}), tidak dirapikan: {}",
            reason,
            clean_path_string(&canonical.to_string_lossy())
        ));
    }
    let folder_text = clean_path_string(&canonical.to_string_lossy());
    let folder_clean = PathBuf::from(&folder_text);

    let mut raw: Vec<(String, PathBuf, PathBuf, u64)> = Vec::new();
    let mut reserved: HashSet<PathBuf> = HashSet::new();
    let mut skipped_hidden = 0usize;
    let mut skipped_subfolders = 0usize;

    let rd =
        std::fs::read_dir(&canonical).map_err(|e| format!("Tidak bisa membaca folder: {}", e))?;
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();

    for path in entries {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let ft = meta.file_type();
        if !ft.is_file() || ft.is_symlink() {
            skipped_subfolders += 1;
            continue;
        }
        if is_hidden_or_system(&meta) {
            skipped_hidden += 1;
            continue;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let category = category_for(ext).to_string();
        let dest_dir = folder_clean.join(&category);
        let dest = unique_dest(&dest_dir, name, &mut reserved);
        let size = meta.len();
        let from = folder_clean.join(name);
        raw.push((category, from, dest, size));
    }

    raw.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Ok(build_plan(
        folder_text,
        false,
        raw,
        skipped_hidden,
        skipped_subfolders,
    ))
}

/// Pindahkan file sesuai rencana dan simpan catatan undo.
pub fn apply(folder: &Path) -> Result<TidyPlan, String> {
    let mut plan = plan(folder)?;
    let folder_path = PathBuf::from(&plan.folder);
    let mut reserved: HashSet<PathBuf> = HashSet::new();
    let mut done: Vec<MoveRecord> = Vec::new();
    let mut failed = 0usize;

    for m in &mut plan.moves {
        let from = PathBuf::from(&m.from);
        let Some(name) = from.file_name().map(|n| n.to_os_string()) else {
            failed += 1;
            continue;
        };
        let dest_dir = PathBuf::from(&m.to)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| folder_path.clone());
        let mut dest = PathBuf::from(&m.to);
        if exists_or_reserved(&dest, &reserved) {
            dest = unique_dest(&dest_dir, &name, &mut reserved);
            m.to = path_to_string(&dest);
        } else {
            reserved.insert(dest.clone());
        }
        if std::fs::create_dir_all(&dest_dir).is_err() {
            failed += 1;
            continue;
        }
        match std::fs::rename(&from, &dest) {
            Ok(()) => done.push(MoveRecord {
                from: m.from.clone(),
                to: m.to.clone(),
            }),
            Err(_) => failed += 1,
        }
    }

    let mut log_path = None;
    if !done.is_empty() {
        let log = TidyLog {
            kind: "tidy".to_string(),
            created_unix: logs::unix_now(),
            folder: plan.folder.clone(),
            moves: done
                .iter()
                .map(|m| MoveRecord {
                    from: m.from.clone(),
                    to: m.to.clone(),
                })
                .collect(),
        };
        if let Ok(value) = serde_json::to_value(&log)
            && let Some(p) = logs::write_log("tidy", &value)
        {
            log_path = Some(path_to_string(&p));
        }
    }

    plan.applied = true;
    plan.done_count = done.len();
    plan.failed_count = failed;
    plan.log_path = log_path;
    Ok(plan)
}

/// Batalkan pemindahan dari catatan undo terbaru atau file catatan tertentu.
pub fn undo(log_path: &Path) -> Result<UndoReport, String> {
    let text = std::fs::read_to_string(log_path)
        .map_err(|e| format!("Tidak bisa membaca catatan {}: {}", log_path.display(), e))?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("Catatan tidak valid: {}", e))?;
    let kind = value
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let log_text = path_to_string(log_path);
    if kind == "clean" {
        return Ok(UndoReport {
            log_path: log_text,
            kind,
            message: "Catatan ini dari pembersih temp/cache. File ada di Recycle Bin. Buka Recycle Bin, pilih file, lalu Restore.".to_string(),
            restored: 0,
            skipped: 0,
            failed: 0,
        });
    }
    if kind != "tidy" {
        return Err(format!("Jenis catatan tidak dikenal: '{}'", kind));
    }
    let log: TidyLog =
        serde_json::from_value(value).map_err(|e| format!("Catatan tidak valid: {}", e))?;

    let mut restored = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    for m in log.moves.iter().rev() {
        let from = Path::new(&m.from);
        let to = Path::new(&m.to);
        if from.exists() {
            skipped += 1;
            continue;
        }
        let Some(parent) = from.parent() else {
            failed += 1;
            continue;
        };
        if std::fs::create_dir_all(parent).is_err() {
            failed += 1;
            continue;
        }
        match std::fs::rename(to, from) {
            Ok(()) => {
                restored += 1;
                if let Some(dir) = to.parent() {
                    let _ = std::fs::remove_dir(dir);
                }
            }
            Err(_) => failed += 1,
        }
    }
    if failed == 0 {
        logs::mark_undone(log_path);
    }
    Ok(UndoReport {
        log_path: log_text,
        kind,
        message: format!("Folder: {}", log.folder),
        restored,
        skipped,
        failed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_extensions() {
        assert_eq!(category_for("PDF"), "Dokumen");
        assert_eq!(category_for("jpg"), "Gambar");
        assert_eq!(category_for("mp4"), "Video");
        assert_eq!(category_for("mp3"), "Musik");
        assert_eq!(category_for("zip"), "Arsip");
        assert_eq!(category_for("exe"), "Installer");
        assert_eq!(category_for("rs"), "Kode");
        assert_eq!(category_for("xyz"), "Lainnya");
        assert_eq!(category_for(""), "Lainnya");
    }
}
