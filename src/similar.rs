use crate::pe::PeInfo;
use crate::scan::Candidate;
use crate::util::path_to_string;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Serialize, Clone)]
pub struct SimilarFile {
    pub path: String,
    pub size: u64,
    pub version: Option<String>,
    /// Waktu ubah (detik Unix).
    pub modified: i64,
}

#[derive(Serialize, Clone)]
pub struct SimilarGroup {
    /// ID pendek yang stabil dalam satu laporan, misalnya "S-0001".
    pub id: String,
    /// "produk" (dari metadata .exe/.dll) atau "nama" (dari nama file).
    pub kind: String,
    pub label: String,
    pub note: String,
    pub files: Vec<SimilarFile>,
}

const NOISE: &[&str] = &[
    "setup",
    "installer",
    "install",
    "portable",
    "final",
    "new",
    "copy",
    "latest",
    "version",
    "ver",
    "win",
    "win32",
    "win64",
    "x64",
    "x86",
    "amd64",
    "arm64",
    "32bit",
    "64bit",
    "bit",
    "bits",
    "full",
    "repack",
    "release",
    "stable",
    "beta",
    "alpha",
    "rc",
    "update",
    "updater",
    "patch",
    "fixed",
    "the",
    "and",
    "for",
    "with",
];

const NOISE_SUFFIX: &[&str] = &[
    "installer",
    "install",
    "setup",
    "portable",
    "update",
    "repack",
    "win64",
    "win32",
    "amd64",
    "64bit",
    "32bit",
    "final",
    "x64",
    "x86",
];

/// Awalan nama yang dibuat otomatis oleh kamera, ponsel, pemindai, atau aplikasi.
/// Setelah angka dibuang, semua file seperti ini jadi "sama", jadi dilewati.
const GENERIC_STEMS: &[&str] = &[
    "img",
    "vid",
    "dsc",
    "dscn",
    "dscf",
    "pxl",
    "mvimg",
    "gopr",
    "gp",
    "dji",
    "pic",
    "photo",
    "image",
    "picture",
    "video",
    "movie",
    "mov",
    "audio",
    "recording",
    "rec",
    "voice",
    "scan",
    "screenshot",
    "screen shot",
    "screen recording",
    "capture",
    "wa",
    "img wa",
    "vid wa",
    "document",
    "doc",
    "untitled",
    "new document",
    "file",
    "download",
    "unnamed",
    "temp",
    "tmp",
    "backup",
    "data",
    "default",
    "index",
    "readme",
    "license",
    "changelog",
    "icon",
    "logo",
    "thumb",
    "cover",
    "page",
    "track",
    "part",
    "chapter",
    "lesson",
    "episode",
];

/// Apakah kunci nama terlalu umum untuk dianggap "serupa".
pub fn is_generic_stem(key: &str) -> bool {
    GENERIC_STEMS.contains(&key)
}

fn is_noise(token: &str) -> bool {
    NOISE.contains(&token)
}

fn clean_token(raw: &str) -> String {
    // Angka murni adalah bagian versi.
    if raw.chars().all(|c| c.is_ascii_digit()) {
        return String::new();
    }
    if is_noise(raw) {
        return String::new();
    }
    // Buang angka di ujung token, misalnya "vlc3" menjadi "vlc".
    let trimmed = raw.trim_end_matches(|c: char| c.is_ascii_digit());
    if trimmed.chars().count() < 2 {
        return String::new();
    }
    let mut token = trimmed.to_string();
    if is_noise(&token) {
        return String::new();
    }
    // Buang akhiran umum yang menempel, misalnya "vlcsetup" menjadi "vlc".
    loop {
        let mut changed = false;
        for suffix in NOISE_SUFFIX {
            if token.len() > suffix.len() && token.ends_with(suffix) {
                let prefix = &token[..token.len() - suffix.len()];
                if prefix.chars().count() >= 3 {
                    token = prefix.to_string();
                    changed = true;
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }
    if token.chars().count() < 2 || is_noise(&token) {
        return String::new();
    }
    token
}

/// Ubah nama file (tanpa ekstensi) menjadi kunci yang tahan terhadap beda versi.
/// Contoh: "vlc-3.0.20-win64" dan "VLCSetup" sama-sama menjadi "vlc".
pub fn normalize_stem(stem: &str) -> String {
    let chars: Vec<char> = stem.chars().collect();
    let mut spaced = String::with_capacity(stem.len() + 8);
    for (i, &c) in chars.iter().enumerate() {
        if c.is_uppercase() && i > 0 {
            let prev = chars[i - 1];
            let next = chars.get(i + 1).copied();
            let boundary = prev.is_lowercase()
                || prev.is_ascii_digit()
                || (prev.is_uppercase() && next.is_some_and(|n| n.is_lowercase()));
            if boundary {
                spaced.push(' ');
            }
        }
        spaced.push(c);
    }
    let lower = spaced.to_lowercase();
    let tokens: Vec<String> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(clean_token)
        .filter(|t| !t.is_empty())
        .collect();
    tokens.join(" ")
}

fn group_total(group: &SimilarGroup) -> u64 {
    group.files.iter().map(|f| f.size).sum()
}

fn is_generic_product(key: &str) -> bool {
    key.contains("operating system") || key.starts_with("microsoft® windows®") || key == "windows"
}

pub fn find_similar(
    candidates: &[Candidate],
    eligible: &[usize],
    hashes: &HashMap<usize, String>,
    pe_infos: &HashMap<usize, PeInfo>,
) -> Vec<SimilarGroup> {
    let mut product_groups: Vec<SimilarGroup> = Vec::new();
    let mut covered: HashSet<usize> = HashSet::new();

    // 1. Kelompokkan berdasarkan nama produk dari metadata file.
    let mut by_product: HashMap<String, Vec<usize>> = HashMap::new();
    for &i in eligible {
        if let Some(info) = pe_infos.get(&i)
            && let Some(name) = &info.product_name
        {
            let key = name.trim().to_lowercase();
            if key.chars().count() >= 3 && !is_generic_product(&key) {
                by_product.entry(key).or_default().push(i);
            }
        }
    }

    for (key, mut idxs) in by_product {
        if idxs.len() < 2 {
            continue;
        }
        let version_of = |i: usize| -> Option<String> {
            pe_infos.get(&i).and_then(|x| x.product_version.clone())
        };
        // Lewati grup yang semua filenya identik (sudah masuk duplikat persis).
        let mut signatures: HashSet<(Option<String>, u64, Option<String>)> = HashSet::new();
        for &i in &idxs {
            signatures.insert((version_of(i), candidates[i].size, hashes.get(&i).cloned()));
        }
        if signatures.len() < 2 {
            continue;
        }
        idxs.sort_by(|&a, &b| {
            version_of(a)
                .unwrap_or_default()
                .cmp(&version_of(b).unwrap_or_default())
                .then_with(|| candidates[a].path.cmp(&candidates[b].path))
        });
        let versions: HashSet<String> = idxs.iter().filter_map(|&i| version_of(i)).collect();
        let label = pe_infos
            .get(&idxs[0])
            .and_then(|x| x.product_name.clone())
            .unwrap_or(key);
        let note = if versions.len() > 1 {
            format!(
                "Produk sama, versi beda ({} versi ditemukan)",
                versions.len()
            )
        } else {
            "Produk sama, versi sama, isi atau ukuran beda".to_string()
        };
        let files = idxs
            .iter()
            .map(|&i| SimilarFile {
                path: path_to_string(&candidates[i].path),
                size: candidates[i].size,
                version: version_of(i),
                modified: candidates[i].modified_secs(),
            })
            .collect();
        covered.extend(idxs.iter().copied());
        product_groups.push(SimilarGroup {
            id: String::new(),
            kind: "produk".to_string(),
            label,
            note,
            files,
        });
    }
    product_groups.sort_by_key(|g| std::cmp::Reverse(group_total(g)));

    // 2. Kelompokkan berdasarkan nama file yang dinormalkan.
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    for &i in eligible {
        if covered.contains(&i) {
            continue;
        }
        let Some(stem) = candidates[i].path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let key = normalize_stem(stem);
        if key.chars().count() < 3 || is_generic_stem(&key) {
            continue;
        }
        by_name.entry(key).or_default().push(i);
    }

    let mut name_groups: Vec<SimilarGroup> = Vec::new();
    for (key, mut idxs) in by_name {
        if idxs.len() < 2 {
            continue;
        }
        // Jika semua file sama ukuran dan sama hash, semuanya identik.
        // Itu sudah dilaporkan sebagai duplikat persis.
        let sizes: HashSet<u64> = idxs.iter().map(|&i| candidates[i].size).collect();
        if sizes.len() == 1 {
            let first = hashes.get(&idxs[0]);
            let all_same = first.is_some() && idxs.iter().all(|&i| hashes.get(&i) == first);
            if all_same {
                continue;
            }
        }
        idxs.sort_by(|&a, &b| candidates[a].path.cmp(&candidates[b].path));
        let files = idxs
            .iter()
            .map(|&i| SimilarFile {
                path: path_to_string(&candidates[i].path),
                size: candidates[i].size,
                version: pe_infos.get(&i).and_then(|x| x.product_version.clone()),
                modified: candidates[i].modified_secs(),
            })
            .collect();
        name_groups.push(SimilarGroup {
            id: String::new(),
            kind: "nama".to_string(),
            label: key,
            note: "Nama mirip setelah versi dan penanda umum dibuang".to_string(),
            files,
        });
    }
    name_groups.sort_by_key(|g| std::cmp::Reverse(group_total(g)));

    product_groups.extend(name_groups);
    for (i, g) in product_groups.iter_mut().enumerate() {
        g.id = format!("S-{:04}", i + 1);
    }
    product_groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_common_markers() {
        assert_eq!(normalize_stem("VLCSetup"), "vlc");
        assert_eq!(normalize_stem("vlc-3.0.20-win64"), "vlc");
        assert_eq!(normalize_stem("vlc-3.0.18 (1)"), "vlc");
        assert_eq!(normalize_stem("GoogleChromeSetup"), "google chrome");
        assert_eq!(normalize_stem("DiskPilot_v1.2.0_x64"), "disk pilot");
        assert_eq!(normalize_stem("report (1)"), "report");
        assert_eq!(normalize_stem("app - Copy"), "app");
        assert_eq!(normalize_stem("setup"), "");
        assert_eq!(normalize_stem("12345"), "");
    }

    #[test]
    fn skips_camera_names() {
        assert!(is_generic_stem(&normalize_stem("IMG_20240101_1234")));
        assert!(is_generic_stem(&normalize_stem("DSC_0042")));
        assert!(is_generic_stem(&normalize_stem("PXL_20231005_101010")));
        assert!(!is_generic_stem(&normalize_stem("vlc-3.0.20-win64")));
    }

    #[test]
    fn keeps_unrelated_names_apart() {
        assert_ne!(normalize_stem("photo"), normalize_stem("video"));
        assert_ne!(normalize_stem("firefox"), normalize_stem("chrome"));
    }
}
