use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Folder catatan undo: folder `data\logs` di samping exe (portable).
pub fn logs_dir() -> Option<PathBuf> {
    crate::util::data_dir().map(|d| d.join("logs"))
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn write_log(prefix: &str, value: &serde_json::Value) -> Option<PathBuf> {
    let dir = logs_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    // Nama unik per milidetik; jika tetap bentrok, tambah penghitung.
    let mut path = dir.join(format!("{}-{}.json", prefix, millis));
    let mut n = 1;
    while path.exists() {
        path = dir.join(format!("{}-{}-{}.json", prefix, millis, n));
        n += 1;
    }
    let text = serde_json::to_string_pretty(value).ok()?;
    std::fs::write(&path, text).ok()?;
    Some(path)
}

/// Ambil catatan terbaru dengan awalan tertentu ("tidy", "clean", "trash").
/// Catatan yang sudah dibatalkan (`.undone.json`) dilewati.
pub fn latest_log_of(prefix: &str) -> Option<PathBuf> {
    let dir = logs_dir()?;
    let mut best: Option<(u128, PathBuf)> = None;
    let head = format!("{}-", prefix);
    for entry in std::fs::read_dir(&dir).ok()?.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with(&head) || !name.ends_with(".json") || name.ends_with(".undone.json") {
            continue;
        }
        let Some(stamp) = name[head.len()..]
            .trim_end_matches(".json")
            .split('-')
            .next()
            .and_then(|s| s.parse::<u128>().ok())
        else {
            continue;
        };
        // Catatan lama memakai detik, yang baru milidetik.
        let stamp = if stamp < 100_000_000_000 {
            stamp * 1000
        } else {
            stamp
        };
        if best.as_ref().is_none_or(|(s, _)| stamp >= *s) {
            best = Some((stamp, path));
        }
    }
    best.map(|(_, p)| p)
}

/// Catatan perapian terbaru yang belum dibatalkan.
pub fn latest_log() -> Option<PathBuf> {
    latest_log_of("tidy")
}

/// Tandai catatan sudah dibatalkan agar Undo berikutnya memakai catatan sebelumnya.
pub fn mark_undone(path: &std::path::Path) {
    if let Some(name) = path.file_name().and_then(|n| n.to_str())
        && let Some(stem) = name.strip_suffix(".json")
    {
        let _ = std::fs::rename(path, path.with_file_name(format!("{}.undone.json", stem)));
    }
}
