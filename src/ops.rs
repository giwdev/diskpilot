//! Aksi yang mengubah disk: kirim file ke Recycle Bin dengan pemeriksaan keamanan.

use crate::logs;
use crate::scan::hash_file;
use crate::util::{path_to_string, protected_reason};
use serde::Serialize;
use std::collections::HashSet;
use std::path::Path;

/// Satu grup duplikat yang akan dibersihkan: semua salinan dan yang ingin dihapus.
pub struct DuplicateRequest {
    pub group_id: String,
    pub files: Vec<String>,
    pub remove: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Failure {
    pub path: String,
    pub reason: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct TrashResult {
    pub moved: Vec<String>,
    pub moved_bytes: u64,
    pub failed: Vec<Failure>,
    pub log_path: Option<String>,
}

impl TrashResult {
    fn fail(&mut self, path: &str, reason: impl Into<String>) {
        self.failed.push(Failure {
            path: path.to_string(),
            reason: reason.into(),
        });
    }
}

fn file_size(path: &str) -> Option<u64> {
    std::fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
}

fn send_to_trash(path: &str, result: &mut TrashResult) {
    if let Some(reason) = protected_reason(path) {
        result.fail(path, format!("dilindungi ({})", reason));
        return;
    }
    let Some(size) = file_size(path) else {
        result.fail(path, "file sudah tidak ada");
        return;
    };
    match trash::delete(Path::new(path)) {
        Ok(()) => {
            result.moved.push(path.to_string());
            result.moved_bytes += size;
        }
        Err(e) => result.fail(path, trash_reason(&e)),
    }
}

/// Alasan gagal yang bisa dibaca. Pesan asli Windows dari crate `trash` berisi
/// kode HRESULT dan teks yang rusak di Windows berbahasa non-Inggris.
fn trash_reason(e: &trash::Error) -> String {
    match e {
        trash::Error::Os { code, .. } => os_reason(*code),
        other => format!("gagal ({})", short_error(&other.to_string())),
    }
}

/// Terjemahan kode Windows (termasuk kode COPYENGINE_E_* dari mesin salin Explorer).
fn os_reason(code: i32) -> String {
    let hr = code as u32;
    let known = match hr {
        0x8027_0021 | 0x8027_0022 | 0x8007_0005 => {
            Some("akses ditolak (butuh izin admin atau file dilindungi)")
        }
        0x8027_0027 | 0x8027_0028 | 0x8007_0020 | 0x8007_0021 => {
            Some("sedang dipakai program lain")
        }
        0x8027_0023 | 0x8027_0024 | 0x8007_0002 | 0x8007_0003 => Some("file sudah tidak ada"),
        0x8027_0025 | 0x8027_0026 => Some("koneksi jaringan terputus"),
        0x8027_001D | 0x8027_001E | 0x8007_00CE => Some("path terlalu panjang"),
        0x8027_0002 => Some("butuh izin administrator"),
        0x8027_0000 | 0x8027_0001 => Some("dibatalkan"),
        0x8027_000D => Some("file terlalu besar untuk Recycle Bin"),
        _ => None,
    };
    let text = match known {
        Some(t) => t.to_string(),
        // Kode Win32 biasa: minta teksnya ke Windows (Unicode, sesuai bahasa sistem).
        None if hr & 0xFFFF_0000 == 0x8007_0000 => {
            short_error(&std::io::Error::from_raw_os_error((hr & 0xFFFF) as i32).to_string())
        }
        None => "gagal".to_string(),
    };
    format!("{} (0x{:08X})", text, hr)
}

/// Alasan dari galat baca/tulis file biasa (bukan dari Recycle Bin).
fn io_reason(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => os_reason((0x8007_0000u32 | (code as u32 & 0xFFFF)) as i32),
        None => short_error(&e.to_string()),
    }
}

fn short_error(text: &str) -> String {
    let t = text.trim();
    if t.chars().count() > 80 {
        let cut: String = t.chars().take(80).collect();
        format!("{}…", cut)
    } else {
        t.to_string()
    }
}

/// Hapus salinan duplikat ke Recycle Bin dengan aman:
/// - setiap grup wajib menyisakan minimal satu salinan yang masih ada di disk;
/// - setiap salinan yang dihapus dicek ulang dengan hash penuh terhadap salinan yang disimpan
///   (melindungi dari file yang berubah sejak dipindai dan dari kecocokan mode cepat);
/// - file di folder sistem ditolak.
pub fn trash_duplicates(requests: &[DuplicateRequest]) -> TrashResult {
    let mut result = TrashResult::default();
    for req in requests {
        let remove: HashSet<&str> = req.remove.iter().map(|s| s.as_str()).collect();
        let keep: Vec<&String> = req
            .files
            .iter()
            .filter(|f| !remove.contains(f.as_str()) && file_size(f).is_some())
            .collect();
        if keep.is_empty() {
            for f in &req.remove {
                result.fail(
                    f,
                    format!(
                        "{}: salinan yang disisakan sudah tidak ada di disk, dibatalkan agar isinya tidak hilang",
                        req.group_id
                    ),
                );
            }
            continue;
        }
        // Hash salinan yang disimpan (yang pertama bisa dibaca).
        let mut keep_hash: Option<(String, u64)> = None;
        for k in &keep {
            if let (Ok(h), Some(sz)) = (hash_file(Path::new(k.as_str())), file_size(k)) {
                keep_hash = Some((h, sz));
                break;
            }
        }
        let Some((keep_hash, keep_size)) = keep_hash else {
            for f in &req.remove {
                result.fail(
                    f,
                    format!("{}: salinan yang disimpan tidak bisa dibaca", req.group_id),
                );
            }
            continue;
        };
        for f in &req.remove {
            match file_size(f) {
                None => {
                    result.fail(f, "file sudah tidak ada");
                    continue;
                }
                Some(sz) if sz != keep_size => {
                    result.fail(f, "isi berubah sejak dipindai (ukuran beda)");
                    continue;
                }
                _ => {}
            }
            match hash_file(Path::new(f)) {
                Ok(h) if h == keep_hash => send_to_trash(f, &mut result),
                Ok(_) => result.fail(f, "isi tidak sama dengan salinan yang disimpan"),
                Err(e) => result.fail(f, format!("tidak bisa dibaca: {}", io_reason(&e))),
            }
        }
    }
    write_log(&mut result, "duplikat");
    result
}

/// Kirim file pilihan ke Recycle Bin tanpa syarat grup (file serupa, file terbesar).
/// File di folder sistem tetap ditolak.
pub fn trash_paths(paths: &[String]) -> TrashResult {
    let mut result = TrashResult::default();
    let mut seen: HashSet<&str> = HashSet::new();
    for p in paths {
        if seen.insert(p.as_str()) {
            send_to_trash(p, &mut result);
        }
    }
    write_log(&mut result, "pilihan");
    result
}

fn write_log(result: &mut TrashResult, source: &str) {
    if result.moved.is_empty() {
        return;
    }
    let log = serde_json::json!({
        "kind": "trash",
        "source": source,
        "created_unix": logs::unix_now(),
        "moved_files": result.moved.len(),
        "moved_bytes": result.moved_bytes,
        "files": result.moved,
        "failed": result.failed,
    });
    if let Some(p) = logs::write_log("trash", &log) {
        result.log_path = Some(path_to_string(&p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_to_remove_last_copy() {
        let dir = std::env::temp_dir().join(format!("diskpilot_ops_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.bin");
        let b = dir.join("b.bin");
        std::fs::write(&a, b"same").unwrap();
        std::fs::write(&b, b"same").unwrap();
        let a = path_to_string(&a);
        let b = path_to_string(&b);
        let res = trash_duplicates(&[DuplicateRequest {
            group_id: "G-0001".into(),
            files: vec![a.clone(), b.clone()],
            remove: vec![a.clone(), b.clone()],
        }]);
        assert!(res.moved.is_empty());
        assert_eq!(res.failed.len(), 2);
        assert!(Path::new(&a).exists() && Path::new(&b).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_changed_copy() {
        let dir = std::env::temp_dir().join(format!("diskpilot_ops2_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.bin");
        let b = dir.join("b.bin");
        std::fs::write(&a, b"same").unwrap();
        std::fs::write(&b, b"diff").unwrap();
        let a = path_to_string(&a);
        let b = path_to_string(&b);
        let res = trash_duplicates(&[DuplicateRequest {
            group_id: "G-0001".into(),
            files: vec![a.clone(), b.clone()],
            remove: vec![b.clone()],
        }]);
        assert!(res.moved.is_empty());
        assert!(Path::new(&b).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_errors_are_readable() {
        assert_eq!(
            os_reason(-2144927704),
            "sedang dipakai program lain (0x80270028)"
        );
        assert!(os_reason(-2144927711).starts_with("akses ditolak"));
        assert!(os_reason(0x1234_5678).ends_with("(0x12345678)"));
        let locked = std::io::Error::from_raw_os_error(32);
        assert_eq!(
            io_reason(&locked),
            "sedang dipakai program lain (0x80070020)"
        );
    }
}
