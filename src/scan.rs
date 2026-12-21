use crate::index::{self, FileRecord, VisualRecord};
use crate::pe;
use crate::similar::{self, SimilarGroup};
use crate::util::{is_cloud_placeholder, is_system_dir, path_to_string, root_index_of};
use crate::visual::{self, VisualFile, VisualGroup};
use rayon::prelude::*;
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::time::{Instant, UNIX_EPOCH};
use walkdir::WalkDir;

#[derive(Serialize, Clone)]
pub struct ExactGroup {
    /// ID pendek yang stabil dalam satu laporan, misalnya "G-0001".
    pub id: String,
    pub hash: String,
    pub size: u64,
    pub waste_bytes: u64,
    pub files: Vec<String>,
    /// Waktu ubah (detik Unix) untuk setiap file, urutan sama dengan `files`.
    pub modified: Vec<i64>,
}

#[derive(Serialize, Clone)]
pub struct LargeFile {
    pub path: String,
    pub size: u64,
    pub modified: i64,
}

#[derive(Serialize)]
pub struct ScanReport {
    /// Lokasi pertama (kompatibel dengan versi lama). Semua lokasi ada di `roots`.
    pub root: String,
    pub roots: Vec<String>,
    pub files_scanned: usize,
    pub total_bytes: u64,
    pub hardlinks_skipped: usize,
    pub unreadable: usize,
    pub cloud_skipped: usize,
    pub system_dirs_skipped: usize,
    pub elapsed_seconds: f64,
    pub cached_files: usize,
    pub index_path: Option<String>,
    pub fast: bool,
    pub exact_duplicates: Vec<ExactGroup>,
    pub similar: Vec<SimilarGroup>,
    pub largest: Vec<LargeFile>,
    /// Apakah pencarian foto mirip dijalankan pada pindai ini.
    pub visual_enabled: bool,
    /// Foto yang tampak sama walau isi filenya berbeda (resize, kompres ulang).
    pub visual: Vec<VisualGroup>,
}

/// Hasil pembandingan beberapa lokasi. Hanya berisi grup yang tersebar di lebih dari satu lokasi.
#[derive(Serialize)]
pub struct CompareReport {
    pub roots: Vec<String>,
    pub files_scanned: usize,
    pub total_bytes: u64,
    pub hardlinks_skipped: usize,
    pub unreadable: usize,
    pub cloud_skipped: usize,
    pub system_dirs_skipped: usize,
    pub elapsed_seconds: f64,
    pub cached_files: usize,
    pub index_path: Option<String>,
    pub fast: bool,
    pub shared_exact: Vec<ExactGroup>,
    pub shared_similar: Vec<SimilarGroup>,
}

/// Pilihan pindai.
#[derive(Clone, Debug)]
pub struct ScanOptions {
    /// Ukuran file minimum (byte) untuk dibandingkan.
    pub min_size: u64,
    /// Baca/tulis indeks SQLite.
    pub use_cache: bool,
    /// Mode cepat: sidik 64 KB awal/tengah/akhir, bukan hash penuh.
    pub fast: bool,
    /// Lewati Windows, Program Files, ProgramData, $Recycle.Bin, dan sejenisnya.
    pub skip_system: bool,
    /// Berapa file terbesar yang disimpan di laporan (0 = tidak ada).
    pub largest: usize,
    /// Cari foto mirip dengan hash persepsi. Membuka setiap gambar ≥ 16 KB.
    pub visual: bool,
    /// Cetak progres ke stderr (CLI).
    pub log: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            min_size: 1024,
            use_cache: true,
            fast: false,
            skip_system: true,
            largest: 500,
            visual: false,
            log: false,
        }
    }
}

/// Tahap pindai, untuk tampilan progres.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Walking = 0,
    QuickHash = 1,
    FullHash = 2,
    Metadata = 3,
    Grouping = 4,
    Saving = 5,
    Visual = 6,
}

impl Phase {
    fn from_u8(v: u8) -> Phase {
        match v {
            1 => Phase::QuickHash,
            2 => Phase::FullHash,
            3 => Phase::Metadata,
            4 => Phase::Grouping,
            5 => Phase::Saving,
            6 => Phase::Visual,
            _ => Phase::Walking,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Phase::Walking => "Menelusuri file",
            Phase::QuickHash => "Mencocokkan sidik cepat",
            Phase::FullHash => "Menghitung hash penuh",
            Phase::Metadata => "Membaca metadata .exe/.dll",
            Phase::Grouping => "Mengelompokkan",
            Phase::Saving => "Menyimpan indeks",
            Phase::Visual => "Membandingkan foto",
        }
    }
}

/// Progres bersama antara thread pindai dan GUI. Juga membawa tanda batal.
#[derive(Default)]
pub struct Progress {
    cancel: AtomicBool,
    phase: AtomicU8,
    pub files: AtomicUsize,
    pub bytes: AtomicU64,
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    current: Mutex<String>,
}

impl Progress {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn phase(&self) -> Phase {
        Phase::from_u8(self.phase.load(Ordering::Relaxed))
    }

    fn set_phase(&self, phase: Phase, total: usize) {
        self.phase.store(phase as u8, Ordering::Relaxed);
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }

    pub fn current(&self) -> String {
        self.current.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn set_current(&self, text: &str) {
        if let Ok(mut s) = self.current.lock() {
            s.clear();
            s.push_str(text);
        }
    }
}

/// Pindai dibatalkan oleh pengguna.
#[derive(Debug)]
pub struct Cancelled;

struct ScanOutcome {
    roots: Vec<String>,
    files_scanned: usize,
    total_bytes: u64,
    hardlinks_skipped: usize,
    unreadable: usize,
    cloud_skipped: usize,
    system_dirs_skipped: usize,
    elapsed_seconds: f64,
    cached_files: usize,
    index_path: Option<String>,
    fast: bool,
    exact_duplicates: Vec<ExactGroup>,
    similar: Vec<SimilarGroup>,
    largest: Vec<LargeFile>,
    visual: Vec<VisualGroup>,
}

pub struct Candidate {
    pub path: PathBuf,
    pub size: u64,
    pub mtime_ns: i64,
}

impl Candidate {
    pub fn modified_secs(&self) -> i64 {
        self.mtime_ns.div_euclid(1_000_000_000)
    }
}

fn mtime_ns(meta: &walkdir::Metadata) -> i64 {
    match meta.modified() {
        Ok(t) => match t.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_nanos().min(i64::MAX as u128) as i64,
            Err(e) => -(e.duration().as_nanos().min(i64::MAX as u128) as i64),
        },
        Err(_) => 0,
    }
}

/// Atribut file Windows (dibaca terpisah karena walkdir tidak menyediakannya).
#[cfg(windows)]
fn file_attributes(path: &Path) -> u32 {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(path)
        .map(|m| m.file_attributes())
        .unwrap_or(0)
}

#[cfg(not(windows))]
fn file_attributes(_path: &Path) -> u32 {
    0
}

/// Hash BLAKE3 seluruh isi file.
pub fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Baca 64 KB pertama untuk memilah kandidat duplikat dengan cepat.
fn quick_hash_file(path: &Path, size: u64) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let want = (size as usize).min(64 * 1024);
    let mut buf = vec![0u8; want];
    let mut total = 0usize;
    while total < want {
        let n = file.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    buf.truncate(total);
    Ok(blake3::hash(&buf).to_hex().to_string())
}

/// Sidik isi cepat: 64 KB awal, 64 KB tengah, dan 64 KB akhir file.
/// File kecil (<= 128 KB) dibaca seluruhnya.
fn segment_hash_file(path: &Path, size: u64) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(&size.to_le_bytes());
    const SEG: u64 = 64 * 1024;
    if size <= 2 * SEG {
        let mut buf = Vec::with_capacity(size as usize);
        file.read_to_end(&mut buf)?;
        hasher.update(&buf);
    } else {
        let mut buf = vec![0u8; SEG as usize];
        file.read_exact(&mut buf)?;
        hasher.update(&buf);
        file.seek(SeekFrom::Start(size / 2 - SEG / 2))?;
        file.read_exact(&mut buf)?;
        hasher.update(&buf);
        file.seek(SeekFrom::Start(size - SEG))?;
        file.read_exact(&mut buf)?;
        hasher.update(&buf);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

fn has_pe_ext(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("exe") | Some("dll")
    )
}

/// Buang root yang berada di dalam root lain, agar file tidak ditelusuri dua kali.
fn dedupe_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let texts: Vec<String> = roots.iter().map(|r| path_to_string(r)).collect();
    let mut keep: Vec<PathBuf> = Vec::new();
    let mut kept_texts: Vec<String> = Vec::new();
    for (i, r) in roots.iter().enumerate() {
        let me = &texts[i];
        let lower = me.trim_end_matches('\\').to_lowercase();
        if kept_texts
            .iter()
            .any(|k| k.trim_end_matches('\\').to_lowercase() == lower)
        {
            continue;
        }
        let nested = texts.iter().enumerate().any(|(j, other)| {
            j != i && {
                let o = other.trim_end_matches('\\').to_lowercase();
                o != lower && root_index_of(me, std::slice::from_ref(other)).is_some()
            }
        });
        if nested {
            continue;
        }
        keep.push(r.clone());
        kept_texts.push(me.clone());
    }
    keep
}

/// Scan satu folder (API lama, dipakai CLI dan tes).
pub fn scan(root: &Path, min_size: u64, use_cache: bool) -> ScanReport {
    let opts = ScanOptions {
        min_size,
        use_cache,
        skip_system: false,
        ..ScanOptions::default()
    };
    match scan_many(&[root.to_path_buf()], &opts, None) {
        Ok(r) => r,
        Err(Cancelled) => unreachable!("tanpa Progress tidak bisa dibatalkan"),
    }
}

/// Scan satu atau beberapa folder/drive sekaligus. Duplikat dicari di semua lokasi.
pub fn scan_many(
    roots: &[PathBuf],
    opts: &ScanOptions,
    progress: Option<&Progress>,
) -> Result<ScanReport, Cancelled> {
    let out = scan_roots(roots, opts, progress)?;
    Ok(ScanReport {
        root: out.roots.first().cloned().unwrap_or_default(),
        roots: out.roots,
        files_scanned: out.files_scanned,
        total_bytes: out.total_bytes,
        hardlinks_skipped: out.hardlinks_skipped,
        unreadable: out.unreadable,
        cloud_skipped: out.cloud_skipped,
        system_dirs_skipped: out.system_dirs_skipped,
        elapsed_seconds: out.elapsed_seconds,
        cached_files: out.cached_files,
        index_path: out.index_path,
        fast: out.fast,
        exact_duplicates: out.exact_duplicates,
        similar: out.similar,
        largest: out.largest,
        visual_enabled: opts.visual,
        visual: out.visual,
    })
}

/// Bandingkan beberapa folder/drive. Hanya grup lintas lokasi yang dilaporkan.
pub fn compare(roots: &[PathBuf], min_size: u64, use_cache: bool, fast: bool) -> CompareReport {
    let opts = ScanOptions {
        min_size,
        use_cache,
        fast,
        skip_system: false,
        largest: 0,
        visual: false,
        log: true,
    };
    match compare_with(roots, &opts, None) {
        Ok(r) => r,
        Err(Cancelled) => unreachable!("tanpa Progress tidak bisa dibatalkan"),
    }
}

pub fn compare_with(
    roots: &[PathBuf],
    opts: &ScanOptions,
    progress: Option<&Progress>,
) -> Result<CompareReport, Cancelled> {
    let out = scan_roots(roots, opts, progress)?;
    let root_texts = out.roots.clone();
    let mut shared_exact: Vec<ExactGroup> = out
        .exact_duplicates
        .into_iter()
        .filter(|g| spans_roots(&g.files, &root_texts))
        .collect();
    for (i, g) in shared_exact.iter_mut().enumerate() {
        g.id = format!("G-{:04}", i + 1);
    }
    let mut shared_similar: Vec<SimilarGroup> = out
        .similar
        .into_iter()
        .filter(|g| {
            let paths: Vec<String> = g.files.iter().map(|f| f.path.clone()).collect();
            spans_roots(&paths, &root_texts)
        })
        .collect();
    for (i, g) in shared_similar.iter_mut().enumerate() {
        g.id = format!("S-{:04}", i + 1);
    }
    Ok(CompareReport {
        roots: root_texts,
        files_scanned: out.files_scanned,
        total_bytes: out.total_bytes,
        hardlinks_skipped: out.hardlinks_skipped,
        unreadable: out.unreadable,
        cloud_skipped: out.cloud_skipped,
        system_dirs_skipped: out.system_dirs_skipped,
        elapsed_seconds: out.elapsed_seconds,
        cached_files: out.cached_files,
        index_path: out.index_path,
        fast: out.fast,
        shared_exact,
        shared_similar,
    })
}

fn spans_roots(files: &[String], roots: &[String]) -> bool {
    let Some(first) = files.first().and_then(|f| root_index_of(f, roots)) else {
        return false;
    };
    files
        .iter()
        .any(|f| root_index_of(f, roots).is_some_and(|i| i != first))
}

fn check_cancel(progress: Option<&Progress>) -> Result<(), Cancelled> {
    match progress {
        Some(p) if p.is_cancelled() => Err(Cancelled),
        _ => Ok(()),
    }
}

fn scan_roots(
    roots: &[PathBuf],
    opts: &ScanOptions,
    progress: Option<&Progress>,
) -> Result<ScanOutcome, Cancelled> {
    let started = Instant::now();
    let log = opts.log;
    let fast = opts.fast;
    let min_size = opts.min_size.max(1);
    let roots = dedupe_roots(roots);
    let roots_text: Vec<String> = roots.iter().map(|r| path_to_string(r)).collect();

    // --- Indeks: muat catatan lama lebih dulu. Mode cepat tidak memakai indeks. ---
    let conn = if opts.use_cache && !fast {
        index::open()
    } else {
        None
    };
    let mut cached: HashMap<String, FileRecord> = HashMap::new();
    if let Some(c) = &conn {
        for root_text in &roots_text {
            if let Some(map) = index::load_scope(c, root_text) {
                cached.extend(map);
            }
        }
    }
    let mut walked_cached: HashSet<String> = HashSet::new();

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut files_scanned = 0usize;
    let mut total_bytes: u64 = 0;
    let mut unreadable = 0usize;
    let mut cloud_skipped = 0usize;
    let mut system_dirs_skipped = 0usize;
    let mut hardlinks_skipped = 0usize;
    let mut largest: BinaryHeap<Reverse<(u64, i64, PathBuf)>> = BinaryHeap::new();
    let mut images: Vec<Candidate> = Vec::new();

    if let Some(p) = progress {
        p.set_phase(Phase::Walking, 0);
    }

    // Telusuri semua lokasi. Symlink dan junction tidak diikuti.
    for (root, root_text) in roots.iter().zip(roots_text.iter()) {
        if log {
            eprintln!("Menelusuri {} ...", root_text);
        }
        let skip_system = opts.skip_system;
        let mut skipped_here = 0usize;
        let walker = WalkDir::new(root).follow_links(false).into_iter();
        let walker = walker.filter_entry(|e| {
            if skip_system && e.depth() > 0 && e.file_type().is_dir() && is_system_dir(e.path()) {
                skipped_here += 1;
                return false;
            }
            true
        });
        for entry in walker {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => {
                    unreadable += 1;
                    continue;
                }
            };
            let ft = entry.file_type();
            if ft.is_dir() || ft.is_symlink() || !ft.is_file() {
                continue;
            }
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => {
                    unreadable += 1;
                    continue;
                }
            };
            files_scanned += 1;
            let size = meta.len();
            total_bytes += size;
            if files_scanned.is_multiple_of(512) {
                check_cancel(progress)?;
                if let Some(p) = progress {
                    p.files.store(files_scanned, Ordering::Relaxed);
                    p.bytes.store(total_bytes, Ordering::Relaxed);
                    p.set_current(&path_to_string(entry.path()));
                }
            }
            if log && files_scanned.is_multiple_of(200_000) {
                eprintln!("  ... {} file ditelusuri", files_scanned);
            }
            let mtime = mtime_ns(&meta);
            if !cached.is_empty() {
                let key = path_to_string(entry.path());
                if cached.contains_key(&key) {
                    walked_cached.insert(key);
                }
            }
            if opts.largest > 0 && size > 0 {
                let full = largest.len() >= opts.largest;
                if !full || largest.peek().is_some_and(|Reverse((s, _, _))| size > *s) {
                    largest.push(Reverse((size, mtime, entry.path().to_path_buf())));
                    if largest.len() > opts.largest {
                        largest.pop();
                    }
                }
            }
            if opts.visual && size >= visual::MIN_IMAGE_BYTES && visual::is_image_path(entry.path())
            {
                images.push(Candidate {
                    path: entry.path().to_path_buf(),
                    size,
                    mtime_ns: mtime,
                });
            }
            if size < min_size {
                continue;
            }
            candidates.push(Candidate {
                path: entry.path().to_path_buf(),
                size,
                mtime_ns: mtime,
            });
        }
        system_dirs_skipped += skipped_here;
        if log {
            eprintln!(
                "  {} selesai. Total file sejauh ini: {} ({} kandidat)",
                root_text,
                files_scanned,
                candidates.len()
            );
        }
    }
    if let Some(p) = progress {
        p.files.store(files_scanned, Ordering::Relaxed);
        p.bytes.store(total_bytes, Ordering::Relaxed);
    }

    // File placeholder awan (OneDrive "sesuai permintaan") tidak boleh dibaca:
    // membacanya memicu unduhan. Atribut hanya dicek untuk file yang akan dibaca
    // (ukuran kembar atau .exe/.dll), agar penelusuran tetap cepat.
    let mut size_count: HashMap<u64, usize> = HashMap::new();
    for c in &candidates {
        *size_count.entry(c.size).or_default() += 1;
    }
    let cloud: HashSet<usize> = (0..candidates.len())
        .into_par_iter()
        .filter(|&i| {
            let c = &candidates[i];
            (size_count.get(&c.size).copied().unwrap_or(0) >= 2 || has_pe_ext(&c.path))
                && is_cloud_placeholder(file_attributes(&c.path))
        })
        .collect();
    cloud_skipped += cloud.len();
    let eligible: Vec<usize> = (0..candidates.len())
        .filter(|i| !cloud.contains(i))
        .collect();
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for &i in &eligible {
        by_size.entry(candidates[i].size).or_default().push(i);
    }

    let mut cached_hit: Vec<Option<FileRecord>> = Vec::with_capacity(candidates.len());
    let mut pre_hashes: HashMap<usize, String> = HashMap::new();
    let mut cached_files = 0usize;
    for (i, cand) in candidates.iter().enumerate() {
        let rec = cached
            .get(&path_to_string(&cand.path))
            .filter(|r| r.size == cand.size && r.mtime_ns == cand.mtime_ns)
            .cloned();
        if let Some(r) = &rec {
            cached_files += 1;
            if let Some(h) = &r.hash {
                pre_hashes.insert(i, h.clone());
            }
        }
        cached_hit.push(rec);
    }

    // --- Duplikat persis: kelompokkan per ukuran, sidik cepat 64 KB, lalu hash penuh. ---
    let mut sizes_with_cached: HashSet<u64> = HashSet::new();
    for indices in by_size.values() {
        if indices.len() >= 2 && indices.iter().any(|i| pre_hashes.contains_key(i)) {
            sizes_with_cached.insert(candidates[indices[0]].size);
        }
    }
    let mut to_quick: Vec<usize> = Vec::new();
    let mut need_full: Vec<usize> = Vec::new();
    for &i in &eligible {
        if pre_hashes.contains_key(&i) {
            continue;
        }
        let size = candidates[i].size;
        if by_size.get(&size).is_none_or(|v| v.len() < 2) {
            continue;
        }
        if sizes_with_cached.contains(&size) && !fast {
            need_full.push(i);
        } else {
            to_quick.push(i);
        }
    }
    check_cancel(progress)?;
    if log && !to_quick.is_empty() {
        eprintln!("Menghitung sidik cepat {} file ...", to_quick.len());
    }
    if let Some(p) = progress {
        p.set_phase(Phase::QuickHash, to_quick.len());
    }
    let total_quick = to_quick.len();
    let quick_step = if fast { 5_000 } else { 100_000 };
    let quick: Vec<(usize, Option<String>)> = to_quick
        .par_iter()
        .map(|&i| {
            if progress.is_some_and(|p| p.is_cancelled()) {
                return (i, None);
            }
            let res = if fast {
                segment_hash_file(&candidates[i].path, candidates[i].size).ok()
            } else {
                quick_hash_file(&candidates[i].path, candidates[i].size).ok()
            };
            let d = progress.map(|p| p.done.fetch_add(1, Ordering::Relaxed) + 1);
            if log && d.is_some_and(|d| d % quick_step == 0) {
                eprintln!("  ... {}/{} sidik", d.unwrap_or(0), total_quick);
            }
            (i, res)
        })
        .collect();
    check_cancel(progress)?;
    let mut hashes: HashMap<usize, String> = pre_hashes;
    if fast {
        for (i, q) in quick {
            if let Some(q) = q {
                hashes.insert(i, q);
            }
        }
    } else {
        let mut quick_buckets: HashMap<(u64, String), Vec<usize>> = HashMap::new();
        for (i, q) in quick {
            if let Some(q) = q {
                quick_buckets
                    .entry((candidates[i].size, q))
                    .or_default()
                    .push(i);
            }
        }
        for idxs in quick_buckets.into_values() {
            if idxs.len() >= 2 {
                need_full.extend(idxs);
            }
        }
        // Urutan indeks mengikuti urutan folder supaya pembacaan disk berurutan.
        need_full.sort_unstable();
        if log && !need_full.is_empty() {
            eprintln!("Menghitung hash penuh {} file ...", need_full.len());
        }
        if let Some(p) = progress {
            p.set_phase(Phase::FullHash, need_full.len());
        }
        let total_full = need_full.len();
        let full: Vec<(usize, Option<String>)> = need_full
            .par_iter()
            .map(|&i| {
                if progress.is_some_and(|p| p.is_cancelled()) {
                    return (i, None);
                }
                if let Some(p) = progress {
                    p.set_current(&path_to_string(&candidates[i].path));
                }
                let res = hash_file(&candidates[i].path).ok();
                let d = progress.map(|p| p.done.fetch_add(1, Ordering::Relaxed) + 1);
                if log && d.is_some_and(|d| d % 5_000 == 0) {
                    eprintln!("  ... {}/{} hash penuh", d.unwrap_or(0), total_full);
                }
                (i, res)
            })
            .collect();
        check_cancel(progress)?;
        for (i, h) in full {
            if let Some(h) = h {
                hashes.insert(i, h);
            }
        }
    }

    if let Some(p) = progress {
        p.set_phase(Phase::Grouping, 0);
    }
    let mut exact_duplicates: Vec<ExactGroup> = Vec::new();
    for (size, indices) in &by_size {
        if indices.len() < 2 {
            continue;
        }
        let mut by_hash: HashMap<&str, Vec<usize>> = HashMap::new();
        for &i in indices {
            if let Some(h) = hashes.get(&i) {
                by_hash.entry(h.as_str()).or_default().push(i);
            }
        }
        for (hash, idxs) in by_hash {
            if idxs.len() < 2 {
                continue;
            }
            // Buang hardlink (beberapa path untuk data yang sama) agar tidak dihitung dobel.
            let mut ids: HashSet<file_id::FileId> = HashSet::new();
            let mut unique: Vec<usize> = Vec::with_capacity(idxs.len());
            for &i in &idxs {
                match file_id::get_file_id(&candidates[i].path) {
                    Ok(id) => {
                        if ids.insert(id) {
                            unique.push(i);
                        } else {
                            hardlinks_skipped += 1;
                        }
                    }
                    Err(_) => unique.push(i),
                }
            }
            if unique.len() < 2 {
                continue;
            }
            let mut idxs = unique;
            idxs.sort_by(|&a, &b| candidates[a].path.cmp(&candidates[b].path));
            let waste = size.saturating_mul((idxs.len() - 1) as u64);
            let short_hash: String = hash.chars().take(16).collect();
            exact_duplicates.push(ExactGroup {
                id: String::new(),
                hash: short_hash,
                size: *size,
                waste_bytes: waste,
                files: idxs
                    .iter()
                    .map(|&i| path_to_string(&candidates[i].path))
                    .collect(),
                modified: idxs
                    .iter()
                    .map(|&i| candidates[i].modified_secs())
                    .collect(),
            });
        }
    }
    exact_duplicates.sort_by(|a, b| {
        b.waste_bytes
            .cmp(&a.waste_bytes)
            .then_with(|| a.files.first().cmp(&b.files.first()))
    });
    for (i, g) in exact_duplicates.iter_mut().enumerate() {
        g.id = format!("G-{:04}", i + 1);
    }

    // --- Metadata versi untuk file .exe dan .dll. ---
    let pe_indices: Vec<usize> = eligible
        .iter()
        .copied()
        .filter(|&i| has_pe_ext(&candidates[i].path))
        .collect();
    let mut pe_infos: HashMap<usize, pe::PeInfo> = HashMap::new();
    let mut pe_checked: HashSet<usize> = HashSet::new();
    let mut to_read_pe: Vec<usize> = Vec::new();
    for &i in &pe_indices {
        match cached_hit[i].as_ref().filter(|r| r.pe_checked) {
            Some(rec) => {
                pe_checked.insert(i);
                if rec.product_name.is_some() || rec.product_version.is_some() {
                    pe_infos.insert(
                        i,
                        pe::PeInfo {
                            product_name: rec.product_name.clone(),
                            product_version: rec.product_version.clone(),
                            company_name: None,
                        },
                    );
                }
            }
            None => to_read_pe.push(i),
        }
    }
    check_cancel(progress)?;
    if log && !to_read_pe.is_empty() {
        eprintln!("Membaca metadata {} file .exe/.dll ...", to_read_pe.len());
    }
    if let Some(p) = progress {
        p.set_phase(Phase::Metadata, to_read_pe.len());
    }
    let read: Vec<(usize, Option<pe::PeInfo>)> = to_read_pe
        .par_iter()
        .map(|&i| {
            if progress.is_some_and(|p| p.is_cancelled()) {
                return (i, None);
            }
            let info = pe::read_version_info(&candidates[i].path);
            if let Some(p) = progress {
                p.done.fetch_add(1, Ordering::Relaxed);
            }
            (i, info)
        })
        .collect();
    check_cancel(progress)?;
    for (i, info) in read {
        pe_checked.insert(i);
        if let Some(info) = info {
            pe_infos.insert(i, info);
        }
    }

    if let Some(p) = progress {
        p.set_phase(Phase::Grouping, 0);
    }
    let similar = similar::find_similar(&candidates, &eligible, &hashes, &pe_infos);

    // --- Foto mirip (hash persepsi). ---
    let cloud_paths: HashSet<&Path> = cloud
        .iter()
        .map(|&i| candidates[i].path.as_path())
        .collect();
    let (visual_groups, visual_cloud) = if opts.visual {
        find_visual(
            &images,
            &exact_duplicates,
            &roots_text,
            &cloud_paths,
            conn.as_ref(),
            log,
            progress,
        )?
    } else {
        (Vec::new(), 0)
    };
    cloud_skipped += visual_cloud;

    // --- Perbarui indeks: simpan yang baru/berubah, hapus yang sudah tidak ada. ---
    if let Some(conn) = &conn {
        if log {
            eprintln!("Memperbarui indeks ...");
        }
        if let Some(p) = progress {
            p.set_phase(Phase::Saving, 0);
        }
        let mut dirty: HashMap<String, FileRecord> = HashMap::new();
        for (i, cand) in candidates.iter().enumerate() {
            let old = cached_hit[i].as_ref();
            // Hash lama tetap sah selama ukuran dan waktu ubah sama, walau file ini
            // tidak perlu di-hash ulang kali ini (misalnya ukurannya kini unik).
            let new_hash = hashes
                .get(&i)
                .cloned()
                .or_else(|| old.and_then(|r| r.hash.clone()));
            let checked = pe_checked.contains(&i) || old.is_some_and(|r| r.pe_checked);
            let new_pe = pe_infos.get(&i);
            let new_name = new_pe.and_then(|p| p.product_name.clone()).or_else(|| {
                if pe_checked.contains(&i) {
                    None
                } else {
                    old.and_then(|r| r.product_name.clone())
                }
            });
            let new_version = new_pe.and_then(|p| p.product_version.clone()).or_else(|| {
                if pe_checked.contains(&i) {
                    None
                } else {
                    old.and_then(|r| r.product_version.clone())
                }
            });
            let changed = match old {
                None => true,
                Some(rec) => {
                    rec.hash != new_hash
                        || rec.pe_checked != checked
                        || rec.product_name != new_name
                        || rec.product_version != new_version
                }
            };
            if !changed {
                continue;
            }
            dirty.insert(
                path_to_string(&cand.path),
                FileRecord {
                    size: cand.size,
                    mtime_ns: cand.mtime_ns,
                    hash: new_hash,
                    pe_checked: checked,
                    product_name: new_name,
                    product_version: new_version,
                },
            );
        }
        // Catatan basi: tidak ditemui saat penelusuran DAN memang sudah tidak ada di disk.
        // (File di folder yang dilewati atau di bawah ukuran minimum tetap disimpan.)
        let stale: Vec<String> = cached
            .keys()
            .filter(|k| !walked_cached.contains(*k))
            .filter(|k| std::fs::symlink_metadata(k.as_str()).is_err())
            .cloned()
            .collect();
        if !dirty.is_empty() || !stale.is_empty() {
            // Gagal menulis indeks tidak boleh menggagalkan scan.
            let _ = index::save(conn, &dirty, &stale);
        }
    }

    let mut largest_list: Vec<LargeFile> = largest
        .into_iter()
        .map(|Reverse((size, mtime, path))| LargeFile {
            path: path_to_string(&path),
            size,
            modified: mtime.div_euclid(1_000_000_000),
        })
        .collect();
    largest_list.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));

    Ok(ScanOutcome {
        roots: roots_text,
        files_scanned,
        total_bytes,
        hardlinks_skipped,
        unreadable,
        cloud_skipped,
        system_dirs_skipped,
        elapsed_seconds: started.elapsed().as_secs_f64(),
        cached_files,
        index_path: conn
            .as_ref()
            .and_then(|_| index::index_path())
            .map(|p| path_to_string(&p)),
        fast,
        exact_duplicates,
        similar,
        largest: largest_list,
        visual: visual_groups,
    })
}

/// Hash persepsi semua gambar, lalu kelompokkan yang tampak sama.
/// Mengembalikan grup dan jumlah file awan yang dilewati.
fn find_visual(
    images: &[Candidate],
    exact: &[ExactGroup],
    roots_text: &[String],
    cloud_known: &HashSet<&Path>,
    conn: Option<&rusqlite::Connection>,
    log: bool,
    progress: Option<&Progress>,
) -> Result<(Vec<VisualGroup>, usize), Cancelled> {
    if images.is_empty() {
        return Ok((Vec::new(), 0));
    }
    // Gambar yang belum diunduh dari awan tidak dibuka.
    let cloud: HashSet<usize> = (0..images.len())
        .into_par_iter()
        .filter(|&i| is_cloud_placeholder(file_attributes(&images[i].path)))
        .collect();
    let new_cloud = cloud
        .iter()
        .filter(|&&i| !cloud_known.contains(images[i].path.as_path()))
        .count();

    let mut cached: HashMap<String, VisualRecord> = HashMap::new();
    if let Some(c) = conn {
        for r in roots_text {
            if let Some(map) = index::load_visual_scope(c, r) {
                cached.extend(map);
            }
        }
    }
    let keys: Vec<String> = images.iter().map(|c| path_to_string(&c.path)).collect();
    let mut records: Vec<Option<VisualRecord>> = vec![None; images.len()];
    let mut to_hash: Vec<usize> = Vec::new();
    for (i, c) in images.iter().enumerate() {
        if cloud.contains(&i) {
            continue;
        }
        match cached.get(&keys[i]) {
            // Catatan tanpa sidik warna berasal dari versi lama: hitung ulang.
            Some(r)
                if r.size == c.size
                    && r.mtime_ns == c.mtime_ns
                    && (r.phash.is_none() || r.color.is_some()) =>
            {
                records[i] = Some(r.clone())
            }
            _ => to_hash.push(i),
        }
    }

    check_cancel(progress)?;
    if log && !to_hash.is_empty() {
        eprintln!("Membandingkan {} foto ...", to_hash.len());
    }
    if let Some(p) = progress {
        p.set_phase(Phase::Visual, to_hash.len());
    }
    // Membuka gambar butuh memori besar (foto 12 MP ≈ 36 MB); batasi jumlah thread.
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(8);
    let hashed: Vec<(usize, VisualRecord)> = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .map(|pool| {
            pool.install(|| {
                to_hash
                    .par_iter()
                    .filter_map(|&i| {
                        if progress.is_some_and(|p| p.is_cancelled()) {
                            return None;
                        }
                        if let Some(p) = progress {
                            p.set_current(&keys[i]);
                        }
                        let h = visual::hash_image(&images[i].path);
                        if let Some(p) = progress {
                            p.done.fetch_add(1, Ordering::Relaxed);
                        }
                        Some((
                            i,
                            VisualRecord {
                                size: images[i].size,
                                mtime_ns: images[i].mtime_ns,
                                phash: h.map(|h| h.hash),
                                color: h.map(|h| h.color),
                                width: h.map_or(0, |h| h.width),
                                height: h.map_or(0, |h| h.height),
                            },
                        ))
                    })
                    .collect()
            })
        })
        .unwrap_or_default();
    check_cancel(progress)?;
    let mut dirty: HashMap<String, VisualRecord> = HashMap::new();
    for (i, r) in hashed {
        dirty.insert(keys[i].clone(), r.clone());
        records[i] = Some(r);
    }
    if let Some(c) = conn {
        let walked: HashSet<&str> = keys.iter().map(|k| k.as_str()).collect();
        let stale: Vec<String> = cached
            .keys()
            .filter(|k| !walked.contains(k.as_str()))
            .filter(|k| std::fs::symlink_metadata(k.as_str()).is_err())
            .cloned()
            .collect();
        if !dirty.is_empty() || !stale.is_empty() {
            let _ = index::save_visual(c, &dirty, &stale);
        }
    }

    if let Some(p) = progress {
        p.set_phase(Phase::Grouping, 0);
    }
    let usable: Vec<usize> = (0..images.len())
        .filter(|&i| {
            records[i]
                .as_ref()
                .is_some_and(|r| r.phash.is_some() && r.color.is_some())
        })
        .collect();
    let sigs: Vec<visual::Signature> = usable
        .iter()
        .map(|&i| {
            let r = records[i].as_ref();
            visual::Signature {
                hash: r.and_then(|r| r.phash).unwrap_or(0),
                color: r.and_then(|r| r.color).unwrap_or(0),
            }
        })
        .collect();
    // Salinan identik (byte sama) sudah tampil di "Duplikat persis": satu grup foto
    // mirip harus berisi minimal dua isi file yang berbeda.
    let exact_of: HashMap<&str, &str> = exact
        .iter()
        .flat_map(|g| g.files.iter().map(move |f| (f.as_str(), g.id.as_str())))
        .collect();
    let mut groups: Vec<VisualGroup> = Vec::new();
    // Urutan "paling layak disimpan": resolusi terbesar, lalu file terbesar.
    let rank = |m: usize| {
        let i = usable[m];
        let r = records[i].as_ref();
        (
            Reverse(r.map_or(0, |r| r.width as u64 * r.height as u64)),
            Reverse(images[i].size),
            keys[i].as_str(),
        )
    };
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    for mut members in visual::group_hashes(&sigs) {
        members.sort_by_key(|&m| rank(m));
        clusters.extend(visual::split_by_anchor(&members, &sigs));
    }
    for members in clusters {
        let idx: Vec<(usize, u64)> = members.iter().map(|&m| (usable[m], sigs[m].hash)).collect();
        let distinct: HashSet<&str> = idx
            .iter()
            .map(|&(i, _)| {
                exact_of
                    .get(keys[i].as_str())
                    .copied()
                    .unwrap_or(keys[i].as_str())
            })
            .collect();
        if distinct.len() < 2 {
            continue;
        }
        let best = idx[0].1;
        let files = idx
            .iter()
            .map(|&(i, h)| {
                let r = records[i].as_ref().unwrap();
                VisualFile {
                    path: keys[i].clone(),
                    size: images[i].size,
                    modified: images[i].modified_secs(),
                    width: r.width,
                    height: r.height,
                    similarity: visual::similarity(best, h),
                }
            })
            .collect();
        groups.push(VisualGroup {
            id: String::new(),
            files,
        });
    }
    // Grup yang paling banyak menghemat ruang lebih dulu.
    groups.sort_by_key(|g| Reverse(g.files.iter().skip(1).map(|f| f.size).sum::<u64>()));
    for (i, g) in groups.iter_mut().enumerate() {
        g.id = format!("F-{:04}", i + 1);
    }
    Ok((groups, new_cloud))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("diskpilot_scan_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finds_duplicates_across_roots_and_largest() {
        let base = temp_dir("multi");
        let a = base.join("a");
        let b = base.join("b");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let data = vec![7u8; 5000];
        std::fs::write(a.join("x.bin"), &data).unwrap();
        std::fs::write(b.join("x copy.bin"), &data).unwrap();
        std::fs::write(b.join("big.bin"), vec![1u8; 9000]).unwrap();
        let opts = ScanOptions {
            min_size: 1,
            use_cache: false,
            largest: 2,
            ..ScanOptions::default()
        };
        // Root bersarang (base dan base\a) tidak boleh membuat file dihitung dua kali.
        let report = scan_many(&[a.clone(), b.clone(), base.clone()], &opts, None).unwrap();
        assert_eq!(report.roots.len(), 1);
        assert_eq!(report.files_scanned, 3);
        assert_eq!(report.exact_duplicates.len(), 1);
        assert_eq!(report.exact_duplicates[0].id, "G-0001");
        assert_eq!(report.exact_duplicates[0].files.len(), 2);
        assert_eq!(report.exact_duplicates[0].modified.len(), 2);
        assert_eq!(report.largest.len(), 2);
        assert_eq!(report.largest[0].size, 9000);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn cancel_stops_scan() {
        let base = temp_dir("cancel");
        for i in 0..2000 {
            std::fs::write(base.join(format!("f{}.txt", i)), b"x").unwrap();
        }
        let progress = Progress::new();
        progress.cancel();
        let opts = ScanOptions {
            use_cache: false,
            ..ScanOptions::default()
        };
        assert!(scan_many(std::slice::from_ref(&base), &opts, Some(&progress)).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn finds_visually_similar_photos() {
        use image::{DynamicImage, Rgb, RgbImage};
        let base = temp_dir("visual");
        let mut img = RgbImage::new(800, 600);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let v = ((x * 7 + y * 3) % 256) as u8 / 2
                + if (x / 100 + y / 150) % 2 == 0 { 100 } else { 0 };
            *p = Rgb([v, 255 - v, v / 3]);
        }
        let photo = DynamicImage::ImageRgb8(img);
        photo.save(base.join("asli.png")).unwrap();
        std::fs::copy(base.join("asli.png"), base.join("asli - Copy.png")).unwrap();
        photo
            .resize(320, 240, image::imageops::FilterType::Lanczos3)
            .to_rgb8()
            .save_with_format(base.join("kiriman WA.jpg"), image::ImageFormat::Jpeg)
            .unwrap();
        let opts = ScanOptions {
            min_size: 1,
            use_cache: false,
            visual: true,
            ..ScanOptions::default()
        };
        let report = scan_many(std::slice::from_ref(&base), &opts, None).unwrap();
        assert_eq!(
            report.exact_duplicates.len(),
            1,
            "salinan identik tetap duplikat persis"
        );
        assert_eq!(report.visual.len(), 1);
        let g = &report.visual[0];
        assert_eq!(g.id, "F-0001");
        assert_eq!(g.files.len(), 3);
        assert_eq!((g.files[0].width, g.files[0].height), (800, 600));
        assert!(
            g.files
                .iter()
                .any(|f| f.path.ends_with("kiriman WA.jpg") && f.similarity >= 90)
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
