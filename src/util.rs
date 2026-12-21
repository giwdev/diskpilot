use std::path::{Path, PathBuf};

/// Folder data aplikasi.
/// Untuk aplikasi portable: folder `data` di samping exe. Jika folder itu tidak
/// bisa ditulis, pakai folder data pengguna (LOCALAPPDATA / home).
/// Bisa diubah lewat variabel lingkungan DISKPILOT_DATA_DIR.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("DISKPILOT_DATA_DIR") {
        let path = PathBuf::from(dir);
        if !path.as_os_str().is_empty() {
            std::fs::create_dir_all(&path).ok()?;
            return Some(path);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let portable = dir.join("data");
        if std::fs::create_dir_all(&portable).is_ok() {
            let probe = portable.join(".tulis-tes");
            if std::fs::write(&probe, b"ok").is_ok() {
                let _ = std::fs::remove_file(&probe);
                return Some(portable);
            }
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.trim().is_empty()
    {
        let path = PathBuf::from(local).join("diskpilot");
        std::fs::create_dir_all(&path).ok()?;
        return Some(path);
    }
    std::env::var("HOME")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .map(|h| {
            PathBuf::from(h)
                .join(".local")
                .join("share")
                .join("diskpilot")
        })
}

/// Ubah jumlah byte menjadi teks yang mudah dibaca, misalnya "1.5 MB".
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", bytes)
    } else if value >= 100.0 {
        format!("{:.0} {}", value, UNITS[unit])
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

/// Buang awalan path Windows "\\?\" supaya mudah dibaca.
pub fn clean_path_string(text: &str) -> String {
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text.to_string()
    }
}

pub fn path_to_string(path: &Path) -> String {
    clean_path_string(&path.to_string_lossy())
}

/// Cari lokasi (root) tempat sebuah path berada. Mengembalikan indeks root.
/// Root terpanjang yang cocok menang (untuk root bersarang).
pub fn root_index_of(path: &str, roots: &[String]) -> Option<usize> {
    let p = path.to_lowercase();
    let mut best: Option<(usize, usize)> = None;
    for (i, r) in roots.iter().enumerate() {
        let root = r.trim_end_matches('\\').to_lowercase();
        let inside = p == root
            || (p.len() > root.len() && p.starts_with(&root) && p.as_bytes()[root.len()] == b'\\');
        if inside && best.is_none_or(|(_, len)| root.len() > len) {
            best = Some((i, root.len()));
        }
    }
    best.map(|(i, _)| i)
}

/// Normalkan path untuk perbandingan: huruf kecil, `\\`, tanpa awalan `\\?\\`, tanpa `\\` di akhir.
pub fn norm_path_text(text: &str) -> String {
    let forward = text.replace('/', "\\");
    let clean = clean_path_string(&forward).to_lowercase();
    clean.trim_end_matches('\\').to_string()
}

fn is_inside(path: &str, root: &str) -> bool {
    path == root
        || (path.len() > root.len()
            && path.starts_with(root)
            && path.as_bytes()[root.len()] == b'\\')
}

fn env_norm(var: &str) -> Option<String> {
    std::env::var(var)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| norm_path_text(&v))
}

/// Folder sistem utama (Windows, Program Files, ProgramData).
fn system_roots() -> Vec<(&'static str, String)> {
    vec![
        (
            "Windows",
            env_norm("SystemRoot").unwrap_or_else(|| r"c:\windows".to_string()),
        ),
        (
            "Program Files",
            env_norm("ProgramFiles").unwrap_or_else(|| r"c:\program files".to_string()),
        ),
        (
            "Program Files (x86)",
            env_norm("ProgramFiles(x86)").unwrap_or_else(|| r"c:\program files (x86)".to_string()),
        ),
        (
            "ProgramData",
            env_norm("ProgramData").unwrap_or_else(|| r"c:\programdata".to_string()),
        ),
    ]
}

/// Nama folder di akar drive mana pun yang selalu milik sistem.
const ROOT_SYSTEM_DIRS: &[&str] = &[
    "$recycle.bin",
    "system volume information",
    "$winreagent",
    "$windows.~bt",
    "$windows.~ws",
    "$sysreset",
    "config.msi",
    "recovery",
    "windows.old",
];

/// Alasan sebuah file tidak boleh dihapus dari aplikasi, atau `None` jika boleh.
/// Berlaku untuk folder sistem pada drive sistem dan folder sistem di akar drive mana pun.
pub fn protected_reason(path: &str) -> Option<&'static str> {
    let p = norm_path_text(path);
    for (label, root) in system_roots() {
        if is_inside(&p, &root) {
            return Some(label);
        }
    }
    // Akar drive: "x:" atau "x:\nama\..."
    let bytes = p.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        if bytes.len() == 2 {
            return Some("akar drive");
        }
        if let Some(rest) = p.get(3..) {
            let first = rest.split('\\').next().unwrap_or("");
            if ROOT_SYSTEM_DIRS.contains(&first) {
                return Some("folder sistem");
            }
            if rest.split('\\').count() == 1 {
                let name = first;
                if matches!(
                    name,
                    "pagefile.sys" | "hiberfil.sys" | "swapfile.sys" | "dumpstack.log.tmp"
                ) {
                    return Some("file sistem");
                }
            }
        }
    }
    None
}

/// Apakah folder ini dilewati saat pindai disk dengan opsi "lewati folder sistem".
pub fn is_system_dir(path: &Path) -> bool {
    let p = norm_path_text(&path.to_string_lossy());
    if system_roots().iter().any(|(_, root)| p == *root) {
        return true;
    }
    let bytes = p.as_bytes();
    if bytes.len() > 3 && bytes[1] == b':' && bytes[2] == b'\\' {
        let rest = &p[3..];
        if !rest.contains('\\') && ROOT_SYSTEM_DIRS.contains(&rest) {
            return true;
        }
    }
    false
}

/// File placeholder awan (OneDrive dan sejenisnya). Membacanya akan memicu unduhan.
pub fn is_cloud_placeholder(attrs: u32) -> bool {
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x40000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x400000;
    attrs
        & (FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
}

/// Format jumlah dengan pemisah ribuan titik, misalnya 1.284.551.
pub fn format_count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// Format durasi singkat: "41 dtk", "9 mnt 41 dtk", "1 jam 3 mnt".
pub fn format_duration(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s < 60 {
        format!("{:.1} dtk", secs.max(0.0))
    } else if s < 3600 {
        format!("{} mnt {} dtk", s / 60, s % 60)
    } else {
        format!("{} jam {} mnt", s / 3600, (s % 3600) / 60)
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct DriveInfo {
    /// Contoh: "C:\\"
    pub root: String,
    pub label: String,
    pub file_system: String,
    /// "lokal", "lepasan", "jaringan", "cd", "ram", "lain"
    pub kind: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

/// Daftar drive yang terpasang dan bisa dibaca.
#[cfg(windows)]
pub fn list_drives() -> Vec<DriveInfo> {
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    };
    use windows::core::HSTRING;
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{}:\\", letter);
        let wide = HSTRING::from(root.as_str());
        let kind = match unsafe { GetDriveTypeW(&wide) } {
            2 => "lepasan",
            3 => "lokal",
            4 => "jaringan",
            5 => "cd",
            6 => "ram",
            _ => "lain",
        };
        let mut free = 0u64;
        let mut total = 0u64;
        let ok = unsafe { GetDiskFreeSpaceExW(&wide, None, Some(&mut total), Some(&mut free)) };
        if ok.is_err() {
            continue; // drive kosong (mis. CD tanpa disk)
        }
        let mut name = [0u16; 261];
        let mut fs = [0u16; 261];
        let _ = unsafe {
            GetVolumeInformationW(&wide, Some(&mut name), None, None, None, Some(&mut fs))
        };
        let to_string = |buf: &[u16]| {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..end])
        };
        out.push(DriveInfo {
            root,
            label: to_string(&name),
            file_system: to_string(&fs),
            kind: kind.to_string(),
            total_bytes: total,
            free_bytes: free,
        });
    }
    out
}

#[cfg(not(windows))]
pub fn list_drives() -> Vec<DriveInfo> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(10 * 1024 * 1024), "10.0 MB");
        assert_eq!(format_bytes(200 * 1024 * 1024), "200 MB");
    }

    #[test]
    fn strips_verbatim_prefix() {
        assert_eq!(clean_path_string(r"\\?\C:\data\a.txt"), r"C:\data\a.txt");
        assert_eq!(clean_path_string(r"\\?\UNC\srv\share\a"), r"\\srv\share\a");
        assert_eq!(clean_path_string(r"C:\data\a.txt"), r"C:\data\a.txt");
    }

    #[test]
    fn finds_root_of_path() {
        let roots = vec![
            r"C:\".to_string(),
            r"D:\Data".to_string(),
            r"D:\Data\Foto".to_string(),
        ];
        assert_eq!(root_index_of(r"C:\a.txt", &roots), Some(0));
        assert_eq!(root_index_of(r"d:\data\x.txt", &roots), Some(1));
        assert_eq!(root_index_of(r"D:\Data\Foto\1.jpg", &roots), Some(2));
        assert_eq!(root_index_of(r"D:\DataLain\1.jpg", &roots), None);
    }

    #[test]
    fn protects_system_paths() {
        assert!(protected_reason(r"C:\Windows\System32\kernel32.dll").is_some());
        assert!(protected_reason(r"E:\$RECYCLE.BIN\S-1\a.txt").is_some());
        assert!(protected_reason(r"D:\System Volume Information\x").is_some());
        assert!(protected_reason(r"C:\pagefile.sys").is_some());
        assert!(protected_reason(r"D:\Film\a.mkv").is_none());
        assert!(protected_reason(r"C:\Users\a\Downloads\setup.exe").is_none());
    }

    #[test]
    fn formats_count_and_duration() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(1234), "1.234");
        assert_eq!(format_count(1284551), "1.284.551");
        assert_eq!(format_duration(581.0), "9 mnt 41 dtk");
    }
}
