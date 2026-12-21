use crate::apps::AppReport;
use crate::clean::CleanReport;
use crate::scan::{CompareReport, ScanReport};
use crate::tidy::{TidyPlan, UndoReport};
use crate::util::format_bytes;

const MAX_FILES_PER_GROUP: usize = 30;
const MAX_TIDY_SHOWN: usize = 40;
const MAX_LARGEST_SHOWN: usize = 50;

pub fn print_scan(r: &ScanReport) {
    println!("Scan selesai: {}", r.roots.join(", "));
    println!("  File dipindai     : {}", r.files_scanned);
    println!("  Total ukuran      : {}", format_bytes(r.total_bytes));
    if r.hardlinks_skipped > 0 {
        println!("  Hardlink dilewati : {}", r.hardlinks_skipped);
    }
    if r.unreadable > 0 {
        println!("  Tidak bisa dibaca : {}", r.unreadable);
    }
    if r.cloud_skipped > 0 {
        println!("  File awan dilewati: {} (tidak diunduh)", r.cloud_skipped);
    }
    if r.system_dirs_skipped > 0 {
        println!("  Folder sistem dilewati: {}", r.system_dirs_skipped);
    }
    println!("  Waktu             : {:.1} detik", r.elapsed_seconds);
    if let Some(p) = &r.index_path {
        println!(
            "  Indeks            : {} ({} file dipakai ulang)",
            p, r.cached_files
        );
    }
    println!();

    println!("== DUPLIKAT PERSIS (isi file sama) ==");
    if r.exact_duplicates.is_empty() {
        println!("Tidak ada duplikat persis.");
    } else {
        let total_waste: u64 = r.exact_duplicates.iter().map(|g| g.waste_bytes).sum();
        println!(
            "{} grup. {} bisa dihemat jika satu salinan dihapus.",
            r.exact_duplicates.len(),
            format_bytes(total_waste)
        );
        for (n, g) in r.exact_duplicates.iter().enumerate() {
            println!();
            let _ = n;
            println!(
                "{} — {} file x {} — bisa dihemat {} (hash {})",
                g.id,
                g.files.len(),
                format_bytes(g.size),
                format_bytes(g.waste_bytes),
                g.hash
            );
            for (k, file) in g.files.iter().enumerate() {
                if k >= MAX_FILES_PER_GROUP {
                    println!(
                        "  ... dan {} file lain",
                        g.files.len() - MAX_FILES_PER_GROUP
                    );
                    break;
                }
                println!("  - {}", file);
            }
        }
    }
    println!();

    println!("== FILE SERUPA (nama atau aplikasi mirip, versi bisa beda) ==");
    if r.similar.is_empty() {
        println!("Tidak ada file serupa.");
    } else {
        println!(
            "{} grup. Periksa manual sebelum menghapus.",
            r.similar.len()
        );
        for g in &r.similar {
            println!();
            let tag = if g.kind == "produk" {
                "Produk sama"
            } else {
                "Nama mirip"
            };
            println!("{} [{}] {} — {}", g.id, tag, g.label, g.note);
            for (k, f) in g.files.iter().enumerate() {
                if k >= MAX_FILES_PER_GROUP {
                    println!(
                        "  ... dan {} file lain",
                        g.files.len() - MAX_FILES_PER_GROUP
                    );
                    break;
                }
                let version = match &f.version {
                    Some(v) => format!("versi {}", v),
                    None => "versi ?".to_string(),
                };
                println!("  - {} | {} | {}", version, format_bytes(f.size), f.path);
            }
        }
    }
    if !r.visual.is_empty() {
        println!();
        println!("== FOTO MIRIP (tampak sama, isi file berbeda) ==");
        println!(
            "{} grup. Periksa manual: resolusi dan kualitas bisa berbeda.",
            r.visual.len()
        );
        for g in &r.visual {
            println!();
            println!("{} — {} foto", g.id, g.files.len());
            for f in &g.files {
                println!(
                    "  - {:>4}x{:<4} | mirip {:>3}% | {:>9} | {}",
                    f.width,
                    f.height,
                    f.similarity,
                    format_bytes(f.size),
                    f.path
                );
            }
        }
    }
    if !r.largest.is_empty() {
        println!();
        println!("== FILE TERBESAR ==");
        for f in r.largest.iter().take(MAX_LARGEST_SHOWN) {
            println!("  {:>10}  {}", format_bytes(f.size), f.path);
        }
        if r.largest.len() > MAX_LARGEST_SHOWN {
            println!(
                "  ... dan {} file lain (pakai --json untuk semua)",
                r.largest.len() - MAX_LARGEST_SHOWN
            );
        }
    }
    println!();
    println!("Tidak ada file yang dihapus. Ini hanya laporan.");
}

pub fn print_apps(r: &AppReport) {
    println!("Aplikasi terpasang terbaca: {}", r.total);
    println!();

    println!("== APLIKASI SAMA ATAU SERUPA (versi bisa beda) ==");
    if r.similar.is_empty() {
        println!("Tidak ada aplikasi yang terlihat sama atau serupa.");
    } else {
        println!("{} grup.", r.similar.len());
        for g in &r.similar {
            println!();
            println!("[{}] {}", g.label, g.note);
            for a in &g.apps {
                let mut parts = vec![a.name.clone()];
                if let Some(v) = &a.version {
                    parts.push(format!("versi {}", v));
                }
                if let Some(p) = &a.publisher {
                    parts.push(p.clone());
                }
                println!("  - {}", parts.join(" | "));
                match &a.location {
                    Some(loc) => println!("      lokasi: {}", loc),
                    None => println!("      lokasi: tidak tercatat di Registry"),
                }
            }
        }
    }
    println!();
    println!("Tidak ada aplikasi yang dihapus. Ini hanya laporan.");
}

fn root_tag(path: &str, roots: &[String]) -> String {
    match crate::util::root_index_of(path, roots) {
        Some(i) => format!("[{}]", i + 1),
        None => "[?]".to_string(),
    }
}

pub fn print_compare(r: &CompareReport) {
    println!("== BANDINGKAN LOKASI ==");
    for (i, root) in r.roots.iter().enumerate() {
        println!("  [{}] {}", i + 1, root);
    }
    println!("  File dipindai : {}", r.files_scanned);
    println!("  Total ukuran  : {}", format_bytes(r.total_bytes));
    if r.hardlinks_skipped > 0 {
        println!("  Hardlink dilewati : {}", r.hardlinks_skipped);
    }
    if r.unreadable > 0 {
        println!("  Tidak bisa dibaca : {}", r.unreadable);
    }
    println!("  Waktu         : {:.1} detik", r.elapsed_seconds);
    if r.fast {
        println!(
            "  Mode          : cepat (sidik 64 KB awal, tengah, akhir; isi file tidak dibaca penuh)"
        );
    }
    if let Some(p) = &r.index_path {
        println!(
            "  Indeks        : {} ({} file dipakai ulang)",
            p, r.cached_files
        );
    }
    println!();

    println!("== FILE SAMA PERSIS DI LEBIH DARI SATU LOKASI ==");
    if r.shared_exact.is_empty() {
        println!("Tidak ada.");
    } else {
        let total_waste: u64 = r.shared_exact.iter().map(|g| g.waste_bytes).sum();
        println!(
            "{} grup. {} bisa dihemat jika salinan berlebih dihapus.",
            r.shared_exact.len(),
            format_bytes(total_waste)
        );
        for (n, g) in r.shared_exact.iter().enumerate() {
            println!();
            println!(
                "Grup {} — {} file x {} — hash {}",
                n + 1,
                g.files.len(),
                format_bytes(g.size),
                g.hash
            );
            for (k, file) in g.files.iter().enumerate() {
                if k >= MAX_FILES_PER_GROUP {
                    println!(
                        "  ... dan {} file lain",
                        g.files.len() - MAX_FILES_PER_GROUP
                    );
                    break;
                }
                println!("  - {} {}", root_tag(file, &r.roots), file);
            }
        }
    }
    println!();

    println!("== FILE ATAU APLIKASI SERUPA DI LEBIH DARI SATU LOKASI ==");
    if r.shared_similar.is_empty() {
        println!("Tidak ada.");
    } else {
        println!(
            "{} grup. Periksa manual sebelum menghapus.",
            r.shared_similar.len()
        );
        for g in &r.shared_similar {
            println!();
            let tag = if g.kind == "produk" {
                "Produk sama"
            } else {
                "Nama mirip"
            };
            println!("{} [{}] {} — {}", g.id, tag, g.label, g.note);
            for (k, f) in g.files.iter().enumerate() {
                if k >= MAX_FILES_PER_GROUP {
                    println!(
                        "  ... dan {} file lain",
                        g.files.len() - MAX_FILES_PER_GROUP
                    );
                    break;
                }
                let version = match &f.version {
                    Some(v) => format!("versi {}", v),
                    None => "versi ?".to_string(),
                };
                println!(
                    "  - {} | {} | {} {}",
                    version,
                    format_bytes(f.size),
                    root_tag(&f.path, &r.roots),
                    f.path
                );
            }
        }
    }
    println!();
    println!("Tidak ada file yang dihapus. Ini hanya laporan.");
}

pub fn print_clean(r: &CleanReport) {
    println!("== PEMBERSIH TEMP DAN CACHE ==");
    if r.applied {
        println!("Mode: eksekusi (file dikirim ke Recycle Bin).");
    } else {
        println!(
            "Mode: pratinjau (belum ada file yang dipindahkan). Pakai --apply untuk mengirim ke Recycle Bin."
        );
    }
    if r.older_than_days == 0 {
        println!("Umur file: semua umur.");
    } else {
        println!("Hanya file yang lebih tua dari {} hari.", r.older_than_days);
    }
    println!();
    let mut any_shown = false;
    for c in &r.categories {
        if c.roots.is_empty() {
            continue;
        }
        any_shown = true;
        let status = if c.accessible {
            String::new()
        } else {
            " [tidak bisa diakses, coba jalankan sebagai admin]".to_string()
        };
        println!(
            "  {:<16} {:<22} : {} file, {}{}",
            format!("[{}]", c.id),
            c.label,
            c.file_count,
            format_bytes(c.total_bytes),
            status
        );
    }
    if !any_shown {
        println!("  Tidak ada lokasi cache/temp yang ditemukan.");
    }
    println!();
    println!(
        "Total: {} file, {}",
        r.total_files,
        format_bytes(r.total_bytes)
    );

    if !r.applied {
        for c in &r.categories {
            if c.sample.is_empty() {
                continue;
            }
            println!();
            println!("Contoh di [{}]:", c.id);
            for p in &c.sample {
                println!("  - {}", p);
            }
        }
        if r.total_files > 0 {
            println!();
            println!("Jalankan ulang dengan --apply untuk mengirim file di atas ke Recycle Bin.");
        }
        println!("Tidak ada file yang dipindahkan. Ini hanya laporan.");
    } else {
        println!();
        println!(
            "Dipindahkan ke Recycle Bin: {} file, {}",
            r.moved_files,
            format_bytes(r.moved_bytes)
        );
        if r.failed_files > 0 {
            println!(
                "Gagal dipindahkan (mungkin sedang dipakai): {} file",
                r.failed_files
            );
        }
        if let Some(p) = &r.log_path {
            println!("Catatan disimpan: {}", p);
        }
        println!("Pulihkan lewat Recycle Bin bila ada yang salah.");
    }
}

pub fn print_tidy(p: &TidyPlan) {
    println!("== RAPIKAN FOLDER ==");
    println!("Folder: {}", p.folder);
    if p.applied {
        println!("Mode: eksekusi.");
    } else {
        println!(
            "Mode: pratinjau (belum ada file yang dipindahkan). Pakai --apply untuk memindahkan."
        );
    }
    println!();
    if p.moves.is_empty() {
        println!("Tidak ada file yang perlu dipindahkan.");
    } else {
        for c in &p.by_category {
            println!(
                "  {} -> {}\\{} ({} file, {})",
                c.folder,
                p.folder,
                c.folder,
                c.file_count,
                format_bytes(c.total_bytes)
            );
        }
        if !p.applied {
            println!();
            println!("Rencana pemindahan:");
            for m in p.moves.iter().take(MAX_TIDY_SHOWN) {
                println!("  {}  ->  {}", m.from, m.to);
            }
            if p.moves.len() > MAX_TIDY_SHOWN {
                println!("  ... dan {} file lain", p.moves.len() - MAX_TIDY_SHOWN);
            }
        }
    }
    if p.skipped_hidden > 0 {
        println!("File tersembunyi/sistem dilewati: {}", p.skipped_hidden);
    }
    if p.skipped_subfolders > 0 {
        println!("Subfolder tidak disentuh: {}", p.skipped_subfolders);
    }
    println!();
    if p.applied {
        println!(
            "Dipindahkan: {} file. Gagal: {} file.",
            p.done_count, p.failed_count
        );
        if let Some(log) = &p.log_path {
            println!("Catatan undo: {}", log);
        }
        if p.done_count > 0 {
            println!("Batalkan dengan perintah: diskpilot undo");
        }
    } else if !p.moves.is_empty() {
        println!("Jalankan ulang dengan --apply untuk memindahkan file.");
        println!("Tidak ada file yang dipindahkan. Ini hanya laporan.");
    }
}

pub fn print_undo(r: &UndoReport) {
    println!("== UNDO ==");
    println!("Catatan: {}", r.log_path);
    if !r.message.is_empty() {
        println!("{}", r.message);
    }
    if r.kind == "tidy" {
        println!(
            "Dikembalikan: {} file. Dilewati karena file asal sudah ada: {} file. Gagal: {} file.",
            r.restored, r.skipped, r.failed
        );
    }
}
