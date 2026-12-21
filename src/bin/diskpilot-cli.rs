use clap::{Parser, Subcommand};
use diskpilot::{apps, clean, logs, report, scan, tidy, util};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "diskpilot-cli",
    version,
    about = "Cari duplikat dan file serupa, bersihkan temp/cache, rapikan folder. Mode bawaan hanya laporan."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Scan folder/drive dan laporkan duplikat persis, file serupa, dan file terbesar
    Scan {
        /// Folder atau drive yang dipindai, boleh lebih dari satu (default: folder saat ini)
        paths: Vec<PathBuf>,
        /// Pindai semua drive lokal dan lepasan (mengabaikan PATHS)
        #[arg(long)]
        all_drives: bool,
        /// Ikut pindai folder sistem (Windows, Program Files, ProgramData, $Recycle.Bin)
        #[arg(long)]
        include_system: bool,
        /// Jumlah file terbesar yang dilaporkan
        #[arg(long, default_value_t = 100)]
        largest: usize,
        /// Cari juga foto mirip (sudah di-resize, dikompres ulang, atau beda format)
        #[arg(long)]
        photos: bool,
        /// Ukuran file minimum dalam byte
        #[arg(long, default_value_t = 1024)]
        min_size: u64,
        /// Jangan baca atau tulis indeks cache
        #[arg(long)]
        no_cache: bool,
        /// Tampilkan hasil dalam format JSON
        #[arg(long)]
        json: bool,
    },
    /// Bandingkan 2 folder/drive atau lebih: cari file atau aplikasi sama/serupa yang ada di lebih dari satu lokasi
    Compare {
        /// Dua folder/drive atau lebih
        #[arg(required = true, num_args = 2..)]
        paths: Vec<PathBuf>,
        /// Ukuran file minimum dalam byte
        #[arg(long, default_value_t = 1024)]
        min_size: u64,
        /// Jangan baca atau tulis indeks cache
        #[arg(long)]
        no_cache: bool,
        /// Mode cepat: cocokkan dari ukuran + 64 KB awal, tengah, akhir file (tanpa hash penuh)
        #[arg(long)]
        fast: bool,
        /// Tampilkan hasil dalam format JSON
        #[arg(long)]
        json: bool,
    },
    /// Lihat aplikasi terpasang yang sama atau serupa (beda versi)
    Apps {
        /// Tampilkan hasil dalam format JSON
        #[arg(long)]
        json: bool,
    },
    /// Bersihkan temp dan cache. Tanpa --apply hanya pratinjau. Dengan --apply file dikirim ke Recycle Bin
    Clean {
        /// Kirim file ke Recycle Bin (default: hanya pratinjau)
        #[arg(long)]
        apply: bool,
        /// Hanya file yang lebih tua dari N hari
        #[arg(long, default_value_t = 7)]
        older_than_days: u64,
        /// Batasi ke kategori tertentu, pisahkan dengan koma. Contoh: chrome,edge,temp-user
        #[arg(long)]
        only: Option<String>,
        /// Tampilkan hasil dalam format JSON
        #[arg(long)]
        json: bool,
    },
    /// Rapikan file di folder ke subfolder per jenis. Tanpa --apply hanya pratinjau
    Tidy {
        /// Folder yang dirapikan
        folder: PathBuf,
        /// Pindahkan file (default: hanya pratinjau)
        #[arg(long)]
        apply: bool,
        /// Tampilkan hasil dalam format JSON
        #[arg(long)]
        json: bool,
    },
    /// Batalkan perapian dari catatan undo terbaru, atau dari file catatan tertentu
    Undo {
        /// File catatan undo (default: catatan terbaru)
        log: Option<PathBuf>,
        /// Tampilkan hasil dalam format JSON
        #[arg(long)]
        json: bool,
    },
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<(), ExitCode> {
    match serde_json::to_string_pretty(value) {
        Ok(text) => {
            println!("{}", text);
            Ok(())
        }
        Err(e) => {
            eprintln!("Gagal membuat JSON: {}", e);
            Err(ExitCode::FAILURE)
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Commands::Scan {
            paths,
            all_drives,
            include_system,
            largest,
            photos,
            min_size,
            no_cache,
            json,
        } => {
            let raw: Vec<PathBuf> = if all_drives {
                util::list_drives()
                    .into_iter()
                    .filter(|d| d.kind == "lokal" || d.kind == "lepasan")
                    .map(|d| PathBuf::from(d.root))
                    .collect()
            } else if paths.is_empty() {
                match std::env::current_dir() {
                    Ok(p) => vec![p],
                    Err(e) => {
                        eprintln!("Gagal membaca folder saat ini: {}", e);
                        return ExitCode::FAILURE;
                    }
                }
            } else {
                paths
            };
            let mut roots = Vec::with_capacity(raw.len());
            for p in raw {
                if !p.exists() {
                    eprintln!("Folder tidak ditemukan: {}", p.display());
                    return ExitCode::FAILURE;
                }
                roots.push(p.canonicalize().unwrap_or(p));
            }
            if roots.is_empty() {
                eprintln!("Tidak ada drive yang bisa dipindai.");
                return ExitCode::FAILURE;
            }
            let opts = scan::ScanOptions {
                min_size,
                use_cache: !no_cache,
                fast: false,
                skip_system: !include_system,
                largest,
                visual: photos,
                log: !json,
            };
            let result = match scan::scan_many(&roots, &opts, None) {
                Ok(r) => r,
                Err(_) => return ExitCode::FAILURE,
            };
            if json {
                if let Err(code) = print_json(&result) {
                    return code;
                }
            } else {
                report::print_scan(&result);
            }
            ExitCode::SUCCESS
        }
        Commands::Compare {
            paths,
            min_size,
            no_cache,
            fast,
            json,
        } => {
            let mut roots: Vec<PathBuf> = Vec::with_capacity(paths.len());
            for p in paths {
                if !p.exists() {
                    eprintln!("Folder atau drive tidak ditemukan: {}", p.display());
                    return ExitCode::FAILURE;
                }
                roots.push(p.canonicalize().unwrap_or(p));
            }
            let result = scan::compare(&roots, min_size, !no_cache, fast);
            if json {
                if let Err(code) = print_json(&result) {
                    return code;
                }
            } else {
                report::print_compare(&result);
            }
            ExitCode::SUCCESS
        }
        Commands::Apps { json } => {
            let result = apps::build_report();
            if json {
                if let Err(code) = print_json(&result) {
                    return code;
                }
            } else {
                report::print_apps(&result);
            }
            ExitCode::SUCCESS
        }
        Commands::Clean {
            apply,
            older_than_days,
            only,
            json,
        } => {
            let result = clean::run(older_than_days, apply, only.as_deref());
            if json {
                if let Err(code) = print_json(&result) {
                    return code;
                }
            } else {
                report::print_clean(&result);
            }
            ExitCode::SUCCESS
        }
        Commands::Tidy {
            folder,
            apply,
            json,
        } => {
            let result = if apply {
                tidy::apply(&folder)
            } else {
                tidy::plan(&folder)
            };
            match result {
                Ok(plan) => {
                    if json {
                        if let Err(code) = print_json(&plan) {
                            return code;
                        }
                    } else {
                        report::print_tidy(&plan);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{}", e);
                    ExitCode::FAILURE
                }
            }
        }
        Commands::Undo { log, json } => {
            let path = match log {
                Some(p) => p,
                None => match logs::latest_log() {
                    Some(p) => p,
                    None => {
                        eprintln!("Belum ada catatan undo.");
                        return ExitCode::FAILURE;
                    }
                },
            };
            match tidy::undo(&path) {
                Ok(result) => {
                    if json {
                        if let Err(code) = print_json(&result) {
                            return code;
                        }
                    } else {
                        report::print_undo(&result);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{}", e);
                    ExitCode::FAILURE
                }
            }
        }
    }
}
