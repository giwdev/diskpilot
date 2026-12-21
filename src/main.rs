#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ui;

use diskpilot::apps::{self, AppReport};
use diskpilot::clean::{self, CleanReport};
use diskpilot::logs;
use diskpilot::ops::{self, DuplicateRequest, TrashResult};
use diskpilot::scan::{
    self, CompareReport, ExactGroup, LargeFile, Phase, Progress, ScanOptions, ScanReport,
};
use diskpilot::similar::SimilarGroup;
use diskpilot::tidy::{self, TidyPlan, UndoReport};
use diskpilot::util::{
    DriveInfo, format_bytes, format_count, format_duration, list_drives, path_to_string,
    protected_reason, root_index_of,
};
use diskpilot::visual::{self, VisualGroup};
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Sense, Stroke, Vec2};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;
use ui::theme::*;
use ui::widgets::{self as w, icon};

const GROUPS_PER_PAGE: usize = 25;
const ROWS_PER_PAGE: usize = 100;
/// Grup foto per halaman: lebih sedikit karena setiap grup memuat pratinjau.
const VISUAL_PER_PAGE: usize = 10;
/// Sisi terpanjang thumbnail yang dimuat (piksel).
const THUMB_PX: u32 = 320;

// ---------------------------------------------------------------------------
// Status aplikasi
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Scan,
    Compare,
    Apps,
    Clean,
    Tidy,
}

#[derive(Clone, Copy, PartialEq)]
enum ScanTarget {
    Drives,
    Folder,
}

#[derive(Clone, Copy, PartialEq)]
enum ResultTab {
    Exact,
    Similar,
    Visual,
    Largest,
}

#[derive(Clone, Copy, PartialEq)]
enum SortKey {
    Waste,
    Size,
    Count,
    Path,
}

#[derive(Clone, Copy, PartialEq)]
enum KeepRule {
    Oldest,
    Newest,
    ShortestPath,
    LongestPath,
}

impl KeepRule {
    fn label(self) -> &'static str {
        match self {
            KeepRule::Oldest => "yang terlama",
            KeepRule::Newest => "yang terbaru",
            KeepRule::ShortestPath => "path terpendek",
            KeepRule::LongestPath => "path terpanjang",
        }
    }
}

/// Pemberitahuan singkat di pojok kanan bawah.
struct Toast {
    kind: w::ToastKind,
    title: String,
    detail: String,
    /// Tombol "Buka Recycle Bin".
    recycle: bool,
    /// Tombol "Lihat rincian" (daftar file yang gagal), menggantikan tombol Recycle Bin.
    details: bool,
    shown: Instant,
}

const TOAST_SECONDS: f32 = 8.0;

#[derive(Clone, Copy, PartialEq)]
enum Owner {
    Scan,
    Compare,
}

enum JobMsg {
    Scan(Result<ScanReport, String>),
    Compare(Result<CompareReport, String>),
    Apps(AppReport),
    Clean(CleanReport),
    TidyPreview(Result<TidyPlan, String>),
    TidyApply(Result<TidyPlan, String>),
    Undo(Result<UndoReport, String>),
    Trash(Owner, TrashResult),
}

struct Job {
    label: String,
    started: Instant,
    progress: Option<Arc<Progress>>,
}

#[derive(Clone)]
enum Confirm {
    Duplicates {
        owner: Owner,
        requests: Vec<(String, Vec<String>, Vec<String>)>,
        files: usize,
        bytes: u64,
    },
    Paths {
        owner: Owner,
        paths: Vec<String>,
        bytes: u64,
        note: &'static str,
    },
    Clean {
        ids: Vec<String>,
        days: u64,
        files: usize,
        bytes: u64,
    },
    Tidy {
        folder: String,
        files: usize,
    },
}

/// Status tampilan hasil (dipakai halaman Pindai dan Bandingkan).
struct ResultsView {
    tab: ResultTab,
    filter: String,
    sort: SortKey,
    keep_rule: KeepRule,
    page_exact: usize,
    page_similar: usize,
    page_largest: usize,
    page_visual: usize,
    checked_exact: HashSet<String>,
    checked_similar: HashSet<String>,
    checked_largest: HashSet<String>,
    checked_visual: HashSet<String>,
    last_trash: Option<TrashResult>,
}

impl ResultsView {
    fn new() -> Self {
        Self {
            tab: ResultTab::Exact,
            filter: String::new(),
            sort: SortKey::Waste,
            keep_rule: KeepRule::Oldest,
            page_exact: 0,
            page_similar: 0,
            page_largest: 0,
            page_visual: 0,
            checked_exact: HashSet::new(),
            checked_similar: HashSet::new(),
            checked_largest: HashSet::new(),
            checked_visual: HashSet::new(),
            last_trash: None,
        }
    }

    fn reset(&mut self) {
        let tab = self.tab;
        let rule = self.keep_rule;
        *self = Self::new();
        self.tab = tab;
        self.keep_rule = rule;
    }

    fn checked_mut(&mut self) -> &mut HashSet<String> {
        match self.tab {
            ResultTab::Exact => &mut self.checked_exact,
            ResultTab::Similar => &mut self.checked_similar,
            ResultTab::Largest => &mut self.checked_largest,
            ResultTab::Visual => &mut self.checked_visual,
        }
    }

    fn forget(&mut self, paths: &HashSet<String>) {
        for set in [
            &mut self.checked_exact,
            &mut self.checked_similar,
            &mut self.checked_largest,
            &mut self.checked_visual,
        ] {
            set.retain(|p| !paths.contains(p));
        }
    }
}

/// Aksi dari daftar hasil, dijalankan setelah daftar selesai digambar.
enum Action {
    Open(String),
    Reveal(String),
    Copy(String),
    TrashOne(String),
    Export,
}

struct App {
    page: Page,
    tx: Sender<JobMsg>,
    rx: Receiver<JobMsg>,
    job: Option<Job>,
    message: Option<(String, bool)>,
    /// Pesan status punya rincian (file yang gagal dikirim ke Recycle Bin).
    message_details: bool,
    /// File yang gagal pada pengiriman terakhir ke Recycle Bin.
    failures: Vec<ops::Failure>,
    show_failures: bool,
    confirm: Option<Confirm>,
    have_icons: bool,
    drives: Vec<DriveInfo>,
    // Pindai
    target: ScanTarget,
    selected_drives: HashSet<String>,
    scan_folder: String,
    min_size: u64,
    skip_system: bool,
    find_photos: bool,
    scan_report: Option<ScanReport>,
    scan_view: ResultsView,
    // Bandingkan
    cmp_a: String,
    cmp_b: String,
    cmp_fast: bool,
    cmp_min_size: u64,
    cmp_report: Option<CompareReport>,
    cmp_view: ResultsView,
    // Aplikasi
    apps_report: Option<AppReport>,
    apps_filter: String,
    // Bersihkan
    clean_days: u64,
    clean_report: Option<CleanReport>,
    clean_selected: HashSet<String>,
    // Rapikan
    tidy_folder: String,
    tidy_plan: Option<TidyPlan>,
    undo_report: Option<UndoReport>,
    /// Folder dari argumen baris perintah: dipindai sekali saat dibuka.
    autoscan: bool,
    toast: Option<Toast>,
    /// Pindai/bandingkan yang sedang berjalan, untuk baris kerangka.
    scanning: Option<Owner>,
}

const SIZE_CHOICES: &[(u64, &str)] = &[
    (1, "Semua ukuran"),
    (1024, "≥ 1 KB"),
    (100 * 1024, "≥ 100 KB"),
    (1024 * 1024, "≥ 1 MB"),
    (10 * 1024 * 1024, "≥ 10 MB"),
    (100 * 1024 * 1024, "≥ 100 MB"),
    (1024 * 1024 * 1024, "≥ 1 GB"),
];

fn size_label(v: u64) -> &'static str {
    SIZE_CHOICES
        .iter()
        .find(|(s, _)| *s == v)
        .map(|(_, l)| *l)
        .unwrap_or("Lainnya")
}

fn default_folder() -> String {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    if home.is_empty() {
        return String::new();
    }
    let downloads = PathBuf::from(&home).join("Downloads");
    if downloads.is_dir() {
        path_to_string(&downloads)
    } else {
        home
    }
}

/// Tanggal dari detik Unix, format YYYY-MM-DD (UTC).
fn ymd(secs: i64) -> String {
    if secs <= 0 {
        return "—".to_string();
    }
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{:04}-{:02}-{:02}", y, m, d)
}

/// Ekstensi yang akan menjalankan program bila "dibuka". Untuk ini hanya "Buka lokasi".
fn is_runnable(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "exe"
            | "msi"
            | "msix"
            | "bat"
            | "cmd"
            | "com"
            | "ps1"
            | "vbs"
            | "vbe"
            | "js"
            | "jse"
            | "wsf"
            | "wsh"
            | "scr"
            | "lnk"
            | "reg"
            | "hta"
            | "cpl"
            | "dll"
            | "sys"
            | "appx"
            | "appxbundle"
            | "msixbundle"
            | "jar"
            | "pif"
    )
}

fn explorer(path: &str, select: bool) {
    // "Buka lokasi": pilih file-nya lewat API shell, yang juga bekerja di jendela
    // dan tab Explorer yang sudah terbuka. `explorer /select` hanya cadangan.
    #[cfg(windows)]
    if select {
        let p = path.to_string();
        std::thread::spawn(move || {
            if !shell_select(&p) {
                explorer_cmd(&p, true);
            }
        });
        return;
    }
    explorer_cmd(path, select);
}

/// Buka folder induk di Explorer dengan file terpilih. false bila gagal.
#[cfg(windows)]
fn shell_select(path: &str) -> bool {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    use windows::core::HSTRING;
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let pidl = ILCreateFromPathW(&HSTRING::from(path));
        let ok = !pidl.is_null() && SHOpenFolderAndSelectItems(pidl, None, 0).is_ok();
        if !pidl.is_null() {
            ILFree(Some(pidl));
        }
        if init {
            CoUninitialize();
        }
        ok
    }
}

fn explorer_cmd(path: &str, select: bool) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let clean = path.replace('"', "");
        let mut cmd = std::process::Command::new("explorer.exe");
        if select {
            cmd.raw_arg(format!("/select,\"{}\"", clean));
        } else {
            cmd.raw_arg(format!("\"{}\"", clean));
        }
        let _ = cmd.spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = (path, select);
    }
}

fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\n', ';']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

// ---------------------------------------------------------------------------
// Aplikasi
// ---------------------------------------------------------------------------

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let have_icons = install_fonts(&cc.egui_ctx);
        apply_style(&cc.egui_ctx);
        let drives = list_drives();
        let selected_drives = drives
            .iter()
            .filter(|d| d.kind == "lokal")
            .map(|d| d.root.clone())
            .collect();
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            page: Page::Scan,
            tx,
            rx,
            job: None,
            message: None,
            message_details: false,
            failures: Vec::new(),
            show_failures: false,
            confirm: None,
            have_icons,
            drives,
            target: ScanTarget::Drives,
            selected_drives,
            scan_folder: default_folder(),
            min_size: 1024 * 1024,
            skip_system: true,
            find_photos: false,
            scan_report: None,
            scan_view: ResultsView::new(),
            cmp_a: String::new(),
            cmp_b: String::new(),
            cmp_fast: true,
            cmp_min_size: 1024 * 1024,
            cmp_report: None,
            cmp_view: ResultsView::new(),
            apps_report: None,
            apps_filter: String::new(),
            clean_days: 7,
            clean_report: None,
            clean_selected: HashSet::new(),
            tidy_folder: String::new(),
            tidy_plan: None,
            undo_report: None,
            autoscan: false,
            toast: None,
            scanning: None,
        };
        // `diskpilot.exe <folder>` (atau folder diseret ke exe): langsung pindai folder itu.
        // `--photos` menyalakan "Cari foto mirip".
        for arg in std::env::args_os().skip(1) {
            if arg == "--photos" {
                app.find_photos = true;
                continue;
            }
            let p = PathBuf::from(arg);
            if p.is_dir() && !app.autoscan {
                app.target = ScanTarget::Folder;
                app.scan_folder = path_to_string(&p);
                app.autoscan = true;
            }
        }
        app
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn start<F>(
        &mut self,
        ctx: &egui::Context,
        label: &str,
        progress: Option<Arc<Progress>>,
        job: F,
    ) where
        F: FnOnce() -> JobMsg + Send + 'static,
    {
        if self.job.is_some() {
            return;
        }
        self.job = Some(Job {
            label: label.to_string(),
            started: Instant::now(),
            progress,
        });
        self.message = None;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let msg = job();
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }

    fn say(&mut self, text: impl Into<String>, error: bool) {
        self.message = Some((text.into(), error));
        self.message_details = false;
    }

    /// Jendela daftar file yang tidak terkirim ke Recycle Bin, beserta alasannya.
    fn show_failures_window(&mut self, ctx: &egui::Context) {
        if !self.show_failures {
            return;
        }
        if self.failures.is_empty() {
            self.show_failures = false;
            return;
        }
        let mut open = true;
        let mut close = false;
        let mut action: Option<Action> = None;
        let n = self.failures.len();
        egui::Window::new(format!("{} file tidak dihapus", format_count(n)))
            .id(egui::Id::new("failures"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([760.0, 420.0])
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                w::muted(
                    ui,
                    "File ini tetap di tempatnya. Penyebab umum: sedang dibuka program lain, tidak ada izin, atau isinya berubah sejak dipindai.",
                );
                ui.add_space(8.0);
                // Ringkasan alasan, terbanyak dulu.
                let mut reasons: Vec<(&str, usize)> = Vec::new();
                for f in &self.failures {
                    match reasons.iter_mut().find(|(r, _)| *r == f.reason) {
                        Some(e) => e.1 += 1,
                        None => reasons.push((&f.reason, 1)),
                    }
                }
                reasons.sort_by_key(|&(_, c)| std::cmp::Reverse(c));
                for (r, c) in reasons.iter().take(5) {
                    ui.label(
                        RichText::new(format!("{} × {}", format_count(*c), r))
                            .size(13.0)
                            .color(DANGER),
                    );
                }
                ui.add_space(8.0);
                w::hairline(ui);
                let row_h = 26.0;
                egui::ScrollArea::vertical()
                    .max_height(ui.available_height() - 44.0)
                    .auto_shrink([false, false])
                    .show_rows(ui, row_h, n, |ui, range| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for f in &self.failures[range] {
                            ui.horizontal(|ui| {
                                ui.set_height(row_h);
                                let hovered = ui.rect_contains_pointer(egui::Rect::from_min_size(
                                    ui.cursor().min,
                                    Vec2::new(ui.available_width(), row_h),
                                ));
                                if w::row_icon(ui, icon::REVEAL, "Buka lokasi di Explorer", true, hovered) {
                                    action = Some(Action::Reveal(f.path.clone()));
                                }
                                if w::row_icon(ui, icon::COPY, "Salin path", true, hovered) {
                                    action = Some(Action::Copy(f.path.clone()));
                                }
                                ui.add_space(4.0);
                                w::cell(ui, 330.0, false, |ui| {
                                    w::cell_text(ui, &f.reason, body(12.5), DANGER, 330.0);
                                });
                                let wd = ui.available_width();
                                w::cell_text(ui, &f.path, mono(12.0), TEXT, wd);
                            });
                        }
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if w::secondary(ui, Some(icon::COPY), "Salin semua path", true).clicked() {
                        let all: Vec<String> = self
                            .failures
                            .iter()
                            .map(|f| format!("{}\t{}", f.path, f.reason))
                            .collect();
                        ui.ctx().copy_text(all.join("\r\n"));
                        action = None;
                    }
                    w::right_aligned(ui, |ui| {
                        if w::secondary(ui, None, "Tutup", true).clicked() {
                            close = true;
                        }
                    });
                });
            });
        if !open || close {
            self.show_failures = false;
        }
        match action {
            Some(Action::Reveal(p)) => explorer(&p, true),
            Some(Action::Copy(p)) => ctx.copy_text(p),
            _ => {}
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context, content: egui::Rect) {
        let Some(t) = &self.toast else { return };
        let age = t.shown.elapsed().as_secs_f32();
        let anchor = content.right_bottom() - egui::vec2(20.0, 16.0);
        let (close, act, hovered) = w::toast(
            ctx,
            anchor,
            t.kind,
            &t.title,
            &t.detail,
            if t.details {
                Some("Lihat rincian")
            } else {
                t.recycle.then_some("Buka Recycle Bin")
            },
            age,
        );
        if act {
            if t.details {
                self.show_failures = true;
            } else {
                explorer("shell:RecycleBinFolder", false);
            }
        }
        if hovered {
            // Tahan selama disorot: mulai hitung ulang dari awal fase tampil.
            if let Some(t) = &mut self.toast {
                t.shown = Instant::now() - std::time::Duration::from_millis(300);
            }
        }
        if close || act || (!hovered && age > TOAST_SECONDS) {
            self.toast = None;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(if age < 0.3 {
                16
            } else {
                250
            }));
        }
    }

    fn notify(
        &mut self,
        kind: w::ToastKind,
        title: impl Into<String>,
        detail: impl Into<String>,
        recycle: bool,
    ) {
        self.toast = Some(Toast {
            kind,
            title: title.into(),
            detail: detail.into(),
            recycle,
            details: false,
            shown: Instant::now(),
        });
    }

    fn handle(&mut self, msg: JobMsg) {
        self.job = None;
        self.scanning = None;
        match msg {
            JobMsg::Scan(Ok(rep)) => {
                let waste: u64 = rep.exact_duplicates.iter().map(|g| g.waste_bytes).sum();
                self.say(
                    format!(
                        "Pindai selesai: {} file, {} grup duplikat ({} bisa dihemat), {} grup serupa{}.",
                        format_count(rep.files_scanned),
                        format_count(rep.exact_duplicates.len()),
                        format_bytes(waste),
                        format_count(rep.similar.len()),
                        if rep.visual_enabled {
                            format!(", {} grup foto mirip", format_count(rep.visual.len()))
                        } else {
                            String::new()
                        }
                    ),
                    false,
                );
                self.notify(
                    w::ToastKind::Done,
                    "Pindai selesai",
                    format!(
                        "{} grup duplikat, {} bisa dihemat.{} {} file dalam {}.",
                        format_count(rep.exact_duplicates.len()),
                        format_bytes(waste),
                        if rep.visual_enabled {
                            format!(" {} grup foto mirip.", format_count(rep.visual.len()))
                        } else {
                            String::new()
                        },
                        format_count(rep.files_scanned),
                        format_duration(rep.elapsed_seconds)
                    ),
                    false,
                );
                self.scan_view.reset();
                self.scan_report = Some(rep);
                self.drives = list_drives();
            }
            JobMsg::Scan(Err(e)) => self.say(e, true),
            JobMsg::Compare(Ok(rep)) => {
                self.say(
                    format!(
                        "Pembandingan selesai: {} grup sama, {} grup serupa lintas lokasi.",
                        format_count(rep.shared_exact.len()),
                        format_count(rep.shared_similar.len())
                    ),
                    false,
                );
                self.notify(
                    w::ToastKind::Done,
                    "Pembandingan selesai",
                    format!(
                        "{} grup sama dan {} grup serupa di kedua lokasi.",
                        format_count(rep.shared_exact.len()),
                        format_count(rep.shared_similar.len())
                    ),
                    false,
                );
                self.cmp_view.reset();
                if self.cmp_view.tab == ResultTab::Largest {
                    self.cmp_view.tab = ResultTab::Exact;
                }
                self.cmp_report = Some(rep);
            }
            JobMsg::Compare(Err(e)) => self.say(e, true),
            JobMsg::Apps(rep) => {
                self.say(
                    format!(
                        "{} aplikasi terbaca, {} grup serupa.",
                        rep.total,
                        rep.similar.len()
                    ),
                    false,
                );
                self.apps_report = Some(rep);
            }
            JobMsg::Clean(rep) => {
                if rep.applied {
                    let mut msg = format!(
                        "Dikirim ke Recycle Bin: {} file ({}).",
                        format_count(rep.moved_files),
                        format_bytes(rep.moved_bytes)
                    );
                    if rep.failed_files > 0 {
                        msg.push_str(&format!(
                            " {} file dilewati (sedang dipakai).",
                            format_count(rep.failed_files)
                        ));
                    }
                    self.notify(
                        w::ToastKind::Bin,
                        format!(
                            "{} file dikirim ke Recycle Bin",
                            format_count(rep.moved_files)
                        ),
                        format!("{} dari temp dan cache.", format_bytes(rep.moved_bytes)),
                        true,
                    );
                    self.say(msg, false);
                } else {
                    self.clean_selected = rep
                        .categories
                        .iter()
                        .filter(|c| c.accessible && c.file_count > 0)
                        .map(|c| c.id.clone())
                        .collect();
                    self.say(
                        format!(
                            "Pratinjau: {} file ({}). Belum ada yang dipindahkan.",
                            format_count(rep.total_files),
                            format_bytes(rep.total_bytes)
                        ),
                        false,
                    );
                }
                self.clean_report = Some(rep);
            }
            JobMsg::TidyPreview(Ok(plan)) => {
                self.say(
                    format!(
                        "Rencana siap: {} file akan dipindahkan. Belum ada yang dipindahkan.",
                        plan.moves.len()
                    ),
                    false,
                );
                self.tidy_plan = Some(plan);
            }
            JobMsg::TidyApply(Ok(plan)) => {
                self.say(
                    format!(
                        "Dipindahkan {} file, gagal {}. Bisa dibatalkan dengan Undo.",
                        plan.done_count, plan.failed_count
                    ),
                    plan.failed_count > 0,
                );
                self.tidy_plan = Some(plan);
            }
            JobMsg::TidyPreview(Err(e)) | JobMsg::TidyApply(Err(e)) => self.say(e, true),
            JobMsg::Undo(Ok(u)) => {
                self.say(
                    format!(
                        "Undo selesai: {} file dikembalikan, {} dilewati, {} gagal.",
                        u.restored, u.skipped, u.failed
                    ),
                    u.failed > 0,
                );
                self.tidy_plan = None;
                self.undo_report = Some(u);
            }
            JobMsg::Undo(Err(e)) => self.say(e, true),
            JobMsg::Trash(owner, result) => {
                let moved: HashSet<String> = result.moved.iter().cloned().collect();
                let mut msg = if result.moved.is_empty() {
                    "Tidak ada file yang dikirim ke Recycle Bin.".to_string()
                } else {
                    format!(
                        "{} file dikirim ke Recycle Bin ({}).",
                        format_count(result.moved.len()),
                        format_bytes(result.moved_bytes)
                    )
                };
                if !result.failed.is_empty() {
                    msg.push_str(&format!(" {} file tidak dihapus.", result.failed.len()));
                }
                let detail = if result.failed.is_empty() {
                    format!(
                        "{} dipindahkan. Bisa dipulihkan dari Recycle Bin.",
                        format_bytes(result.moved_bytes)
                    )
                } else if result.moved.is_empty() {
                    format!(
                        "{} file tidak dihapus. Lihat alasannya di rincian.",
                        format_count(result.failed.len())
                    )
                } else {
                    format!(
                        "{} dipindahkan. {} file tidak dihapus.",
                        format_bytes(result.moved_bytes),
                        format_count(result.failed.len())
                    )
                };
                self.notify(
                    if result.moved.is_empty() {
                        w::ToastKind::Error
                    } else {
                        w::ToastKind::Bin
                    },
                    if result.moved.is_empty() {
                        "Tidak ada file yang dikirim".to_string()
                    } else {
                        format!(
                            "{} file dikirim ke Recycle Bin",
                            format_count(result.moved.len())
                        )
                    },
                    detail,
                    !result.moved.is_empty(),
                );
                self.say(msg, !result.failed.is_empty());
                self.failures = result.failed.clone();
                self.message_details = !result.failed.is_empty();
                if let Some(t) = &mut self.toast {
                    t.details = !result.failed.is_empty();
                }
                match owner {
                    Owner::Scan => {
                        if let Some(r) = &mut self.scan_report {
                            prune(
                                &mut r.exact_duplicates,
                                &mut r.similar,
                                Some(&mut r.largest),
                                Some(&mut r.visual),
                                &moved,
                            );
                        }
                        self.scan_view.forget(&moved);
                        self.scan_view.last_trash = Some(result);
                    }
                    Owner::Compare => {
                        if let Some(r) = &mut self.cmp_report {
                            prune(
                                &mut r.shared_exact,
                                &mut r.shared_similar,
                                None,
                                None,
                                &moved,
                            );
                        }
                        self.cmp_view.forget(&moved);
                        self.cmp_view.last_trash = Some(result);
                    }
                }
                self.drives = list_drives();
            }
        }
    }

    // ---------------- Halaman: Pindai ----------------

    fn page_scan(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        w::page_header(ui, "Pindai", "Duplikat, file beda versi, dan file terbesar");

        ui.horizontal(|ui| {
            w::segmented(
                ui,
                &mut self.target,
                &[
                    (ScanTarget::Drives, "Seluruh disk"),
                    (ScanTarget::Folder, "Satu folder"),
                ],
            );
        });
        ui.add_space(10.0);

        match self.target {
            ScanTarget::Drives => self.drive_picker(ui),
            ScanTarget::Folder => {
                let width = (ui.available_width() - 280.0).clamp(240.0, 640.0);
                w::path_input(
                    ui,
                    "Folder",
                    &mut self.scan_folder,
                    r"Contoh: C:\Users\nama\Downloads",
                    width,
                );
            }
        }
        ui.add_space(8.0);

        let mut start = false;
        ui.horizontal(|ui| {
            ui.add_sized([120.0, 30.0], egui::Label::new(RichText::new("Ukuran minimum").color(MUTED)));
            egui::ComboBox::from_id_salt("min_size")
                .selected_text(size_label(self.min_size))
                .show_ui(ui, |ui| {
                    for (v, l) in SIZE_CHOICES {
                        ui.selectable_value(&mut self.min_size, *v, *l);
                    }
                });
            ui.add_space(12.0);
            ui.checkbox(&mut self.skip_system, "Lewati folder sistem")
                .on_hover_text("Windows, Program Files, ProgramData, $Recycle.Bin, System Volume Information. File di sana tetap tidak bisa dihapus dari aplikasi ini.");
            ui.add_space(12.0);
            ui.checkbox(&mut self.find_photos, "Cari foto mirip")
                .on_hover_text("Membuka setiap gambar ≥ 16 KB (JPG, PNG, WebP, BMP, GIF, TIFF) untuk menemukan foto yang sama walau sudah di-resize, dikompres ulang, atau diganti formatnya. Pindai pertama lebih lama; berikutnya memakai indeks.");
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let label = if self.scan_report.is_some() {
                "Pindai ulang"
            } else {
                "Mulai pindai"
            };
            if w::primary(ui, Some(icon::PLAY), label, !self.busy()).clicked() {
                start = true;
            }
            if self.min_size < 1024 * 1024 && self.target == ScanTarget::Drives {
                w::muted(ui, "File kecil di seluruh disk bisa butuh waktu lama.");
            }
        });

        if start {
            self.start_scan(ctx);
        }
        ui.add_space(16.0);

        let busy = self.busy();
        if self.scanning == Some(Owner::Scan) {
            w::skeleton(
                ui,
                if self.scan_report.is_some() {
                    "Memindai ulang… Jika dibatalkan, hasil sebelumnya muncul kembali."
                } else {
                    "Memindai… Hasil muncul di sini setelah selesai. Progres ada di bilah bawah."
                },
            );
            return;
        }
        let Some(report) = self.scan_report.as_ref() else {
            if !busy {
                w::empty_state(
                    ui,
                    icon::SCAN,
                    "Belum ada hasil",
                    "Pilih drive atau folder, lalu tekan Mulai pindai. Tidak ada file yang diubah sampai Anda mengonfirmasi.",
                );
            }
            return;
        };

        let waste: u64 = report.exact_duplicates.iter().map(|g| g.waste_bytes).sum();
        let mut stats = vec![
            (format_count(report.files_scanned), "file ditelusuri"),
            (format_bytes(report.total_bytes), "total ukuran"),
            (format_count(report.exact_duplicates.len()), "grup duplikat"),
            (format_bytes(waste), "bisa dihemat"),
            (format_duration(report.elapsed_seconds), "waktu"),
        ];
        if report.cloud_skipped > 0 {
            stats.push((format_count(report.cloud_skipped), "file awan dilewati"));
        }
        if report.unreadable > 0 {
            stats.push((format_count(report.unreadable), "tidak bisa dibaca"));
        }
        w::stat_row(ui, &stats);
        ui.label(
            RichText::new(format!("Lokasi: {}", report.roots.join("  ·  ")))
                .size(12.5)
                .color(MUTED),
        );
        ui.add_space(10.0);

        let actions = results_view(
            ui,
            &mut self.scan_view,
            &report.exact_duplicates,
            &report.similar,
            Some(&report.largest),
            report.visual_enabled.then_some(report.visual.as_slice()),
            None,
            busy,
        );
        self.run_actions(Owner::Scan, actions);
    }

    fn drive_picker(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Drive").font(semibold(14.0)).color(TEXT));
            if w::icon_button(ui, icon::REFRESH, "Muat ulang daftar drive", !self.busy()) {
                self.drives = list_drives();
            }
        });
        ui.add_space(4.0);
        let shown: Vec<DriveInfo> = self
            .drives
            .iter()
            .filter(|d| d.kind == "lokal" || d.kind == "lepasan")
            .cloned()
            .collect();
        if shown.is_empty() {
            w::notice(
                ui,
                icon::WARNING,
                "Tidak ada drive yang terbaca.",
                DANGER_BG,
                DANGER,
            );
            return;
        }
        // Daftar drive seperti tabel: centang, huruf, nama, pemakaian, sisa ruang, jenis.
        let bar_w = 220.0;
        for d in &shown {
            let selected = self.selected_drives.contains(&d.root);
            let hovered = w::row_background(ui, false);
            let resp = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = COL_GAP;
                ui.add_space(4.0);
                let mut toggle = false;
                w::cell(ui, 28.0, false, |ui| {
                    let mut sel = selected;
                    if ui.add(egui::Checkbox::without_text(&mut sel)).changed() {
                        toggle = true;
                    }
                });
                w::cell(ui, 28.0, false, |ui| {
                    ui.label(
                        RichText::new(d.root.trim_end_matches('\\'))
                            .font(semibold(13.5))
                            .color(TEXT),
                    );
                });
                let label = if d.label.is_empty() {
                    if d.kind == "lepasan" {
                        "Lepasan".to_string()
                    } else {
                        "Disk lokal".to_string()
                    }
                } else {
                    d.label.clone()
                };
                w::cell(ui, 150.0, false, |ui| {
                    w::cell_text(ui, &label, body(13.5), TEXT, 150.0);
                });
                let used = d.total_bytes.saturating_sub(d.free_bytes);
                let frac = if d.total_bytes > 0 {
                    used as f32 / d.total_bytes as f32
                } else {
                    0.0
                };
                w::cell(ui, bar_w, false, |ui| {
                    w::meter(
                        ui,
                        frac,
                        bar_w,
                        SUNKEN,
                        if frac > 0.9 { DANGER } else { KEEP },
                    );
                });
                w::cell(ui, 190.0, false, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} bebas dari {}",
                            format_bytes(d.free_bytes),
                            format_bytes(d.total_bytes)
                        ))
                        .size(13.0)
                        .color(if frac > 0.9 { DANGER } else { MUTED }),
                    );
                });
                w::cell(ui, 90.0, false, |ui| {
                    ui.label(
                        RichText::new(format!("{} · {}", d.kind, d.file_system))
                            .size(12.5)
                            .color(FAINT),
                    );
                });
                toggle
            });
            let row = resp.response.interact(Sense::click());
            if resp.inner || row.clicked() {
                if selected {
                    self.selected_drives.remove(&d.root);
                } else {
                    self.selected_drives.insert(d.root.clone());
                }
            }
            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        let roots: Vec<PathBuf> = match self.target {
            ScanTarget::Drives => {
                let mut r: Vec<String> = self.selected_drives.iter().cloned().collect();
                r.sort();
                if r.is_empty() {
                    self.say("Pilih minimal satu drive.", true);
                    return;
                }
                r.into_iter().map(PathBuf::from).collect()
            }
            ScanTarget::Folder => {
                let path = self.scan_folder.trim().trim_matches('"').to_string();
                if path.is_empty() {
                    self.say("Isi folder yang ingin dipindai.", true);
                    return;
                }
                let p = PathBuf::from(&path);
                if !p.is_dir() {
                    self.say(format!("Folder tidak ditemukan: {}", path), true);
                    return;
                }
                vec![p.canonicalize().unwrap_or(p)]
            }
        };
        let opts = ScanOptions {
            min_size: self.min_size,
            use_cache: true,
            fast: false,
            skip_system: self.skip_system,
            largest: 500,
            visual: self.find_photos,
            log: false,
        };
        let progress = Arc::new(Progress::new());
        let p2 = progress.clone();
        let label = if roots.len() > 1 {
            format!("Memindai {} drive", roots.len())
        } else {
            format!("Memindai {}", path_to_string(&roots[0]))
        };
        self.scanning = Some(Owner::Scan);
        self.start(ctx, &label, Some(progress), move || {
            JobMsg::Scan(
                scan::scan_many(&roots, &opts, Some(&p2)).map_err(|_| {
                    "Pindai dibatalkan. Hasil sebelumnya tetap ditampilkan.".to_string()
                }),
            )
        });
    }

    fn run_actions(&mut self, owner: Owner, actions: Vec<Action>) {
        for a in actions {
            match a {
                Action::Open(p) => explorer(&p, false),
                Action::Reveal(p) => explorer(&p, true),
                Action::Copy(p) => {
                    self.say(format!("Path disalin: {}", p), false);
                    COPY_REQUEST.with(|c| *c.borrow_mut() = Some(p));
                }
                Action::TrashOne(path) => self.ask_trash_one(owner, path),
                Action::Export => self.export_csv(owner),
            }
        }
    }

    fn view_and_lists(
        &self,
        owner: Owner,
    ) -> (
        &ResultsView,
        &[ExactGroup],
        &[SimilarGroup],
        &[LargeFile],
        &[VisualGroup],
    ) {
        match owner {
            Owner::Scan => {
                let r = self.scan_report.as_ref();
                (
                    &self.scan_view,
                    r.map(|r| r.exact_duplicates.as_slice()).unwrap_or(&[]),
                    r.map(|r| r.similar.as_slice()).unwrap_or(&[]),
                    r.map(|r| r.largest.as_slice()).unwrap_or(&[]),
                    r.map(|r| r.visual.as_slice()).unwrap_or(&[]),
                )
            }
            Owner::Compare => {
                let r = self.cmp_report.as_ref();
                (
                    &self.cmp_view,
                    r.map(|r| r.shared_exact.as_slice()).unwrap_or(&[]),
                    r.map(|r| r.shared_similar.as_slice()).unwrap_or(&[]),
                    &[],
                    &[],
                )
            }
        }
    }

    fn ask_trash_one(&mut self, owner: Owner, path: String) {
        let (view, exact, similar, largest, visual) = self.view_and_lists(owner);
        match view.tab {
            ResultTab::Exact => {
                if let Some(g) = exact.iter().find(|g| g.files.contains(&path)) {
                    self.confirm = Some(Confirm::Duplicates {
                        owner,
                        requests: vec![(g.id.clone(), g.files.clone(), vec![path])],
                        files: 1,
                        bytes: g.size,
                    });
                }
            }
            ResultTab::Similar => {
                let size = similar
                    .iter()
                    .flat_map(|g| g.files.iter())
                    .find(|f| f.path == path)
                    .map(|f| f.size)
                    .unwrap_or(0);
                self.confirm = Some(Confirm::Paths {
                    owner,
                    paths: vec![path],
                    bytes: size,
                    note: "File serupa tidak identik. Pastikan versi ini memang tidak dipakai.",
                });
            }
            ResultTab::Visual => {
                let size = visual
                    .iter()
                    .flat_map(|g| g.files.iter())
                    .find(|f| f.path == path)
                    .map(|f| f.size)
                    .unwrap_or(0);
                self.confirm = Some(Confirm::Paths {
                    owner,
                    paths: vec![path],
                    bytes: size,
                    note: "Foto mirip tidak identik: resolusi atau kualitasnya bisa berbeda. Pastikan versi terbaik tetap disimpan.",
                });
            }
            ResultTab::Largest => {
                let size = largest
                    .iter()
                    .find(|f| f.path == path)
                    .map(|f| f.size)
                    .unwrap_or(0);
                self.confirm = Some(Confirm::Paths {
                    owner,
                    paths: vec![path],
                    bytes: size,
                    note: "Ini bukan duplikat. Pastikan file ini memang tidak dibutuhkan.",
                });
            }
        }
    }

    fn ask_trash_checked(&mut self, owner: Owner) {
        let (view, exact, similar, largest, visual) = self.view_and_lists(owner);
        match view.tab {
            ResultTab::Exact => {
                let mut requests = Vec::new();
                let mut files = 0;
                let mut bytes = 0;
                for g in exact {
                    let remove: Vec<String> = g
                        .files
                        .iter()
                        .filter(|f| view.checked_exact.contains(*f))
                        .cloned()
                        .collect();
                    if remove.is_empty() {
                        continue;
                    }
                    if remove.len() >= g.files.len() {
                        let id = g.id.clone();
                        self.say(
                            format!("{}: semua salinan dicentang. Sisakan minimal satu.", id),
                            true,
                        );
                        return;
                    }
                    files += remove.len();
                    bytes += g.size * remove.len() as u64;
                    requests.push((g.id.clone(), g.files.clone(), remove));
                }
                if files > 0 {
                    self.confirm = Some(Confirm::Duplicates {
                        owner,
                        requests,
                        files,
                        bytes,
                    });
                }
            }
            ResultTab::Similar => {
                let mut paths = Vec::new();
                let mut bytes = 0;
                for f in similar.iter().flat_map(|g| g.files.iter()) {
                    if view.checked_similar.contains(&f.path) {
                        paths.push(f.path.clone());
                        bytes += f.size;
                    }
                }
                if !paths.is_empty() {
                    self.confirm = Some(Confirm::Paths {
                        owner,
                        paths,
                        bytes,
                        note: "File serupa tidak identik. Pastikan versi yang dihapus memang tidak dipakai.",
                    });
                }
            }
            ResultTab::Visual => {
                let mut paths = Vec::new();
                let mut bytes = 0;
                for g in visual {
                    let n = g
                        .files
                        .iter()
                        .filter(|f| view.checked_visual.contains(&f.path))
                        .count();
                    if n > 0 && n >= g.files.len() {
                        let id = g.id.clone();
                        self.say(
                            format!("{}: semua foto dicentang. Sisakan minimal satu.", id),
                            true,
                        );
                        return;
                    }
                    for f in &g.files {
                        if view.checked_visual.contains(&f.path) {
                            paths.push(f.path.clone());
                            bytes += f.size;
                        }
                    }
                }
                if !paths.is_empty() {
                    self.confirm = Some(Confirm::Paths {
                        owner,
                        paths,
                        bytes,
                        note: "Foto mirip tidak identik: resolusi atau kualitasnya bisa berbeda. Pastikan versi terbaik tetap disimpan.",
                    });
                }
            }
            ResultTab::Largest => {
                let mut paths = Vec::new();
                let mut bytes = 0;
                for f in largest {
                    if view.checked_largest.contains(&f.path) {
                        paths.push(f.path.clone());
                        bytes += f.size;
                    }
                }
                if !paths.is_empty() {
                    self.confirm = Some(Confirm::Paths {
                        owner,
                        paths,
                        bytes,
                        note: "File terbesar bukan duplikat. Pastikan file ini memang tidak dibutuhkan.",
                    });
                }
            }
        }
    }

    fn export_csv(&mut self, owner: Owner) {
        let (view, exact, similar, largest, visual) = self.view_and_lists(owner);
        let tab = view.tab;
        let name = match tab {
            ResultTab::Exact => "diskpilot-duplikat.csv",
            ResultTab::Similar => "diskpilot-serupa.csv",
            ResultTab::Largest => "diskpilot-terbesar.csv",
            ResultTab::Visual => "diskpilot-foto-mirip.csv",
        };
        let mut out = String::from("\u{feff}");
        match tab {
            ResultTab::Exact => {
                out.push_str("grup,ukuran_byte,ukuran,diubah,path,dicentang\n");
                for g in exact {
                    for (i, f) in g.files.iter().enumerate() {
                        out.push_str(&format!(
                            "{},{},{},{},{},{}\n",
                            g.id,
                            g.size,
                            csv_field(&format_bytes(g.size)),
                            ymd(g.modified.get(i).copied().unwrap_or(0)),
                            csv_field(f),
                            if view.checked_exact.contains(f) {
                                "ya"
                            } else {
                                ""
                            }
                        ));
                    }
                }
            }
            ResultTab::Similar => {
                out.push_str("grup,jenis,label,versi,ukuran_byte,diubah,path,dicentang\n");
                for g in similar {
                    for f in &g.files {
                        out.push_str(&format!(
                            "{},{},{},{},{},{},{},{}\n",
                            g.id,
                            g.kind,
                            csv_field(&g.label),
                            csv_field(f.version.as_deref().unwrap_or("")),
                            f.size,
                            ymd(f.modified),
                            csv_field(&f.path),
                            if view.checked_similar.contains(&f.path) {
                                "ya"
                            } else {
                                ""
                            }
                        ));
                    }
                }
            }
            ResultTab::Visual => {
                out.push_str("grup,lebar,tinggi,mirip_persen,ukuran_byte,diubah,path,dicentang\n");
                for g in visual {
                    for f in &g.files {
                        out.push_str(&format!(
                            "{},{},{},{},{},{},{},{}\n",
                            g.id,
                            f.width,
                            f.height,
                            f.similarity,
                            f.size,
                            ymd(f.modified),
                            csv_field(&f.path),
                            if view.checked_visual.contains(&f.path) {
                                "ya"
                            } else {
                                ""
                            }
                        ));
                    }
                }
            }
            ResultTab::Largest => {
                out.push_str("ukuran_byte,ukuran,diubah,path\n");
                for f in largest {
                    out.push_str(&format!(
                        "{},{},{},{}\n",
                        f.size,
                        csv_field(&format_bytes(f.size)),
                        ymd(f.modified),
                        csv_field(&f.path)
                    ));
                }
            }
        }
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(name)
            .add_filter("CSV", &["csv"])
            .save_file()
        else {
            return;
        };
        match std::fs::write(&path, out) {
            Ok(()) => self.say(format!("Diekspor ke {}", path_to_string(&path)), false),
            Err(e) => self.say(format!("Gagal menyimpan CSV: {}", e), true),
        }
    }

    // ---------------- Halaman: Bandingkan ----------------

    fn page_compare(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        w::page_header(ui, "Bandingkan", "File yang ada di kedua lokasi");
        let width = (ui.available_width() - 280.0).clamp(240.0, 640.0);
        w::path_input(ui, "Lokasi [1]", &mut self.cmp_a, r"Contoh: E:\", width);
        w::path_input(
            ui,
            "Lokasi [2]",
            &mut self.cmp_b,
            r"Contoh: G:\Backup",
            width,
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_sized([120.0, 30.0], egui::Label::new(RichText::new("Ukuran minimum").color(MUTED)));
            egui::ComboBox::from_id_salt("cmp_min_size")
                .selected_text(size_label(self.cmp_min_size))
                .show_ui(ui, |ui| {
                    for (v, l) in SIZE_CHOICES {
                        ui.selectable_value(&mut self.cmp_min_size, *v, *l);
                    }
                });
            ui.add_space(12.0);
            ui.checkbox(&mut self.cmp_fast, "Mode cepat")
                .on_hover_text("Cocokkan ukuran + 64 KB awal, tengah, dan akhir file. Jauh lebih cepat untuk drive besar. Sebelum menghapus, isi file tetap dicek penuh.");
        });
        ui.add_space(10.0);
        let mut go = false;
        ui.horizontal(|ui| {
            if w::primary(ui, Some(icon::COMPARE), "Bandingkan", !self.busy()).clicked() {
                go = true;
            }
        });
        if go {
            let a = self.cmp_a.trim().trim_matches('"').to_string();
            let b = self.cmp_b.trim().trim_matches('"').to_string();
            if a.is_empty() || b.is_empty() {
                self.say("Isi kedua lokasi dulu.", true);
            } else if !Path::new(&a).is_dir() || !Path::new(&b).is_dir() {
                self.say("Salah satu lokasi tidak ditemukan.", true);
            } else {
                let roots = vec![
                    PathBuf::from(&a)
                        .canonicalize()
                        .unwrap_or(PathBuf::from(&a)),
                    PathBuf::from(&b)
                        .canonicalize()
                        .unwrap_or(PathBuf::from(&b)),
                ];
                let ra = path_to_string(&roots[0]).to_lowercase();
                let rb = path_to_string(&roots[1]).to_lowercase();
                if ra == rb
                    || root_index_of(&ra, std::slice::from_ref(&rb)).is_some()
                    || root_index_of(&rb, std::slice::from_ref(&ra)).is_some()
                {
                    self.say("Lokasi tidak boleh sama atau saling berisi.", true);
                } else {
                    let opts = ScanOptions {
                        min_size: self.cmp_min_size,
                        use_cache: true,
                        fast: self.cmp_fast,
                        skip_system: true,
                        largest: 0,
                        visual: false,
                        log: false,
                    };
                    let progress = Arc::new(Progress::new());
                    let p2 = progress.clone();
                    let label = if opts.fast {
                        "Membandingkan (mode cepat)"
                    } else {
                        "Membandingkan (hash penuh)"
                    };
                    self.scanning = Some(Owner::Compare);
                    self.start(ctx, label, Some(progress), move || {
                        JobMsg::Compare(
                            scan::compare_with(&roots, &opts, Some(&p2))
                                .map_err(|_| "Pembandingan dibatalkan.".to_string()),
                        )
                    });
                }
            }
        }
        ui.add_space(16.0);

        let busy = self.busy();
        if self.scanning == Some(Owner::Compare) {
            w::skeleton(
                ui,
                "Membandingkan… Hasil muncul di sini setelah selesai. Progres ada di bilah bawah.",
            );
            return;
        }
        let Some(report) = self.cmp_report.as_ref() else {
            if !busy {
                w::empty_state(
                    ui,
                    icon::COMPARE,
                    "Belum ada pembandingan",
                    "Isi dua lokasi, lalu tekan Bandingkan. Mode cepat disarankan untuk drive besar.",
                );
            }
            return;
        };
        let waste: u64 = report.shared_exact.iter().map(|g| g.waste_bytes).sum();
        w::stat_row(
            ui,
            &[
                (format_count(report.files_scanned), "file ditelusuri"),
                (format_bytes(report.total_bytes), "total ukuran"),
                (format_count(report.shared_exact.len()), "grup sama"),
                (format_bytes(waste), "bisa dihemat"),
                (format_duration(report.elapsed_seconds), "waktu"),
            ],
        );
        for (i, r) in report.roots.iter().enumerate() {
            ui.label(
                RichText::new(format!("[{}]  {}", i + 1, r))
                    .font(mono(12.5))
                    .color(MUTED),
            );
        }
        if report.fast {
            ui.add_space(4.0);
            w::notice(
                ui,
                icon::INFO,
                "Mode cepat: kecocokan dari ukuran dan potongan isi. Saat menghapus, setiap salinan dicek ulang dengan hash penuh.",
                INFO_BG,
                KEEP_TEXT,
            );
        }
        ui.add_space(10.0);
        let roots = report.roots.clone();
        let actions = results_view(
            ui,
            &mut self.cmp_view,
            &report.shared_exact,
            &report.shared_similar,
            None,
            None,
            Some(&roots),
            busy,
        );
        self.run_actions(Owner::Compare, actions);
    }

    // ---------------- Halaman: Aplikasi ----------------

    fn page_apps(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        w::page_header(
            ui,
            "Aplikasi",
            "Aplikasi terpasang yang sama atau beda versi. Hapus lewat Settings › Apps.",
        );
        ui.horizontal(|ui| {
            let label = if self.apps_report.is_some() {
                "Muat ulang"
            } else {
                "Muat aplikasi terpasang"
            };
            if w::primary(ui, Some(icon::APPS), label, !self.busy()).clicked() {
                self.start(ctx, "Membaca aplikasi terpasang", None, || {
                    JobMsg::Apps(apps::build_report())
                });
            }
            if self.apps_report.is_some() {
                ui.add_space(12.0);
                ui.label(w::icon_text(icon::FILTER, 14.0, MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.apps_filter)
                        .hint_text("Saring nama atau penerbit")
                        .desired_width(260.0)
                        .margin(egui::vec2(8.0, 6.0)),
                );
            }
        });
        ui.add_space(14.0);
        let Some(report) = self.apps_report.as_ref() else {
            w::empty_state(
                ui,
                icon::APPS,
                "Belum ada data",
                "Tekan Muat aplikasi terpasang untuk membaca daftar dari Registry.",
            );
            return;
        };
        w::stat_row(
            ui,
            &[
                (format_count(report.total), "aplikasi terbaca"),
                (format_count(report.similar.len()), "grup serupa"),
            ],
        );
        ui.add_space(8.0);
        if report.similar.is_empty() {
            w::empty_state(
                ui,
                icon::CHECK,
                "Tidak ada aplikasi ganda",
                "Tidak ada aplikasi yang terlihat sama atau serupa.",
            );
            return;
        }
        let f = self.apps_filter.to_lowercase();
        let mut open: Option<String> = None;
        for g in &report.similar {
            if !f.is_empty()
                && !g.label.contains(&f)
                && !g.apps.iter().any(|a| {
                    a.name.to_lowercase().contains(&f)
                        || a.publisher
                            .as_deref()
                            .unwrap_or("")
                            .to_lowercase()
                            .contains(&f)
                })
            {
                continue;
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(&g.label).font(semibold(15.0)).color(TEXT));
                ui.label(RichText::new(&g.note).size(12.5).color(MUTED));
            });
            for a in &g.apps {
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    ui.add_sized(
                        [300.0, 22.0],
                        egui::Label::new(RichText::new(&a.name).color(TEXT)).truncate(),
                    );
                    ui.add_sized(
                        [120.0, 22.0],
                        egui::Label::new(
                            RichText::new(a.version.as_deref().unwrap_or("—"))
                                .font(mono(12.5))
                                .color(MUTED),
                        )
                        .truncate(),
                    );
                    ui.add_sized(
                        [180.0, 22.0],
                        egui::Label::new(
                            RichText::new(a.publisher.as_deref().unwrap_or("—"))
                                .size(12.5)
                                .color(MUTED),
                        )
                        .truncate(),
                    );
                    match &a.location {
                        Some(loc) => {
                            let wdt = (ui.available_width() - 40.0).max(80.0);
                            w::path_label(ui, loc, wdt);
                            if w::icon_button(ui, icon::REVEAL, "Buka folder instalasi", true) {
                                open = Some(loc.clone());
                            }
                        }
                        None => {
                            ui.label(
                                RichText::new("lokasi tidak tercatat")
                                    .size(12.5)
                                    .color(FAINT),
                            );
                        }
                    }
                });
            }
            ui.add_space(4.0);
            w::hairline(ui);
        }
        if let Some(p) = open {
            explorer(&p, false);
        }
    }

    // ---------------- Halaman: Bersihkan ----------------

    fn page_clean(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        w::page_header(
            ui,
            "Bersihkan",
            "Temp, cache browser, crash dump, dan laporan error",
        );
        let mut scan_now = false;
        ui.horizontal(|ui| {
            ui.add_sized(
                [150.0, 30.0],
                egui::Label::new(RichText::new("Lebih tua dari (hari)").color(MUTED)),
            );
            ui.add(
                egui::DragValue::new(&mut self.clean_days)
                    .range(0..=365)
                    .speed(1),
            );
            w::muted(ui, "0 = semua umur");
            ui.add_space(12.0);
            if w::primary(ui, Some(icon::SCAN), "Pindai temp dan cache", !self.busy()).clicked() {
                scan_now = true;
            }
        });
        if scan_now {
            let days = self.clean_days;
            self.start(ctx, "Memindai temp dan cache", None, move || {
                JobMsg::Clean(clean::run(days, false, None))
            });
        }
        ui.add_space(14.0);

        let Some(report) = self.clean_report.as_ref() else {
            w::empty_state(
                ui,
                icon::CLEAN,
                "Belum ada pratinjau",
                "Tekan Pindai temp dan cache. Pratinjau tidak memindahkan apa pun.",
            );
            return;
        };

        if report.applied {
            w::stat_row(
                ui,
                &[
                    (
                        format_count(report.moved_files),
                        "file dikirim ke Recycle Bin",
                    ),
                    (format_bytes(report.moved_bytes), "ukuran"),
                    (
                        format_count(report.failed_files),
                        "dilewati (sedang dipakai)",
                    ),
                ],
            );
            if let Some(p) = &report.log_path {
                ui.label(
                    RichText::new(format!("Catatan: {}", p))
                        .font(mono(12.0))
                        .color(MUTED),
                );
            }
            ui.add_space(6.0);
            w::muted(
                ui,
                "Pulihkan lewat Recycle Bin bila ada yang salah. Tekan Pindai lagi untuk pratinjau baru.",
            );
            return;
        }

        let mut toggles: Vec<(String, bool)> = Vec::new();
        egui::Grid::new("clean_grid")
            .num_columns(5)
            .spacing([16.0, 8.0])
            .striped(false)
            .show(ui, |ui| {
                ui.label("");
                ui.label(RichText::new("Kategori").size(12.5).color(MUTED));
                ui.label(RichText::new("File").size(12.5).color(MUTED));
                ui.label(RichText::new("Ukuran").size(12.5).color(MUTED));
                ui.label(RichText::new("Contoh").size(12.5).color(MUTED));
                ui.end_row();
                for c in &report.categories {
                    if c.roots.is_empty() {
                        continue;
                    }
                    let usable = c.accessible && c.file_count > 0;
                    let mut sel = self.clean_selected.contains(&c.id);
                    if ui
                        .add_enabled(usable, egui::Checkbox::without_text(&mut sel))
                        .changed()
                    {
                        toggles.push((c.id.clone(), sel));
                    }
                    ui.label(
                        RichText::new(&c.label)
                            .font(semibold(14.0))
                            .color(if usable { TEXT } else { FAINT }),
                    );
                    ui.label(RichText::new(format_count(c.file_count)).color(TEXT));
                    if c.accessible {
                        ui.label(RichText::new(format_bytes(c.total_bytes)).color(TEXT));
                    } else {
                        ui.label(RichText::new("perlu hak admin").color(BIN_TEXT));
                    }
                    match c.sample.first() {
                        Some(s) => {
                            w::path_label(ui, s, 420.0);
                        }
                        None => {
                            ui.label("");
                        }
                    }
                    ui.end_row();
                }
            });
        for (id, sel) in toggles {
            if sel {
                self.clean_selected.insert(id);
            } else {
                self.clean_selected.remove(&id);
            }
        }
        ui.add_space(12.0);

        let mut files = 0usize;
        let mut bytes = 0u64;
        let mut ids = Vec::new();
        for c in &report.categories {
            if self.clean_selected.contains(&c.id) && c.accessible && c.file_count > 0 {
                files += c.file_count;
                bytes += c.total_bytes;
                ids.push(c.id.clone());
            }
        }
        let all: HashSet<String> = report
            .categories
            .iter()
            .filter(|c| c.accessible && c.file_count > 0)
            .map(|c| c.id.clone())
            .collect();
        let days = report.older_than_days;
        let mut ask = false;
        ui.horizontal(|ui| {
            if w::secondary(ui, None, "Pilih semua", true).clicked() {
                self.clean_selected = all.clone();
            }
            if w::secondary(ui, None, "Kosongkan", true).clicked() {
                self.clean_selected.clear();
            }
            ui.add_space(8.0);
            let label = format!(
                "Kirim {} file ke Recycle Bin ({})",
                format_count(files),
                format_bytes(bytes)
            );
            if w::bin_button(ui, &label, files > 0 && !self.busy()).clicked() {
                ask = true;
            }
        });
        if ask {
            self.confirm = Some(Confirm::Clean {
                ids,
                days,
                files,
                bytes,
            });
        }
        ui.add_space(6.0);
        w::muted(
            ui,
            "Temp Windows dan cache Windows Update butuh Run as administrator.",
        );
    }

    // ---------------- Halaman: Rapikan ----------------

    fn page_tidy(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        w::page_header(
            ui,
            "Rapikan",
            "Kelompokkan file di satu folder ke subfolder per jenis. Bisa dibatalkan.",
        );
        let width = (ui.available_width() - 280.0).clamp(240.0, 640.0);
        w::path_input(
            ui,
            "Folder",
            &mut self.tidy_folder,
            r"Contoh: C:\Users\nama\Downloads",
            width,
        );
        ui.add_space(8.0);
        let mut preview = false;
        let mut undo_now = false;
        ui.horizontal(|ui| {
            if w::primary(ui, Some(icon::TIDY), "Lihat rencana", !self.busy()).clicked() {
                preview = true;
            }
            if w::secondary(ui, Some(icon::UNDO), "Undo perapian terakhir", !self.busy()).clicked()
            {
                undo_now = true;
            }
        });
        if preview {
            let path = self.tidy_folder.trim().trim_matches('"').to_string();
            if path.is_empty() {
                self.say("Isi folder yang ingin dirapikan.", true);
            } else {
                let p = PathBuf::from(&path);
                self.start(ctx, "Menyiapkan rencana", None, move || {
                    JobMsg::TidyPreview(tidy::plan(&p))
                });
            }
        }
        if undo_now {
            match logs::latest_log() {
                Some(log) => self.start(ctx, "Membatalkan perapian", None, move || {
                    JobMsg::Undo(tidy::undo(&log))
                }),
                None => self.say("Belum ada perapian yang bisa dibatalkan.", true),
            }
        }
        ui.add_space(14.0);

        if let Some(u) = &self.undo_report
            && self.tidy_plan.is_none()
        {
            w::notice(
                ui,
                icon::UNDO,
                &format!(
                    "Undo: {} file dikembalikan, {} dilewati, {} gagal. {}",
                    u.restored, u.skipped, u.failed, u.message
                ),
                INFO_BG,
                KEEP_TEXT,
            );
            ui.add_space(8.0);
        }

        let Some(plan) = self.tidy_plan.as_ref() else {
            w::empty_state(
                ui,
                icon::TIDY,
                "Belum ada rencana",
                "Pilih folder lalu tekan Lihat rencana. Belum ada yang dipindahkan.",
            );
            return;
        };
        let mut stats = vec![
            (format_count(plan.moves.len()), "file di tingkat atas"),
            (
                format_count(plan.skipped_subfolders),
                "subfolder tidak disentuh",
            ),
        ];
        if plan.skipped_hidden > 0 {
            stats.push((
                format_count(plan.skipped_hidden),
                "file tersembunyi dilewati",
            ));
        }
        w::stat_row(ui, &stats);
        ui.label(RichText::new(&plan.folder).font(mono(12.5)).color(MUTED));
        ui.add_space(8.0);
        if plan.moves.is_empty() {
            w::empty_state(
                ui,
                icon::CHECK,
                "Sudah rapi",
                "Tidak ada file di tingkat atas folder ini yang perlu dipindahkan.",
            );
            return;
        }
        egui::Grid::new("tidy_cat")
            .num_columns(3)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                for c in &plan.by_category {
                    ui.label(RichText::new(&c.folder).font(semibold(14.0)).color(TEXT));
                    ui.label(
                        RichText::new(format!("{} file", format_count(c.file_count))).color(TEXT),
                    );
                    ui.label(RichText::new(format_bytes(c.total_bytes)).color(MUTED));
                    ui.end_row();
                }
            });
        ui.add_space(10.0);
        if plan.applied {
            w::stat_row(
                ui,
                &[
                    (format_count(plan.done_count), "dipindahkan"),
                    (format_count(plan.failed_count), "gagal"),
                ],
            );
            if let Some(log) = &plan.log_path {
                ui.label(
                    RichText::new(format!("Catatan undo: {}", log))
                        .font(mono(12.0))
                        .color(MUTED),
                );
            }
            return;
        }
        let mut ask = false;
        let folder = plan.folder.clone();
        let count = plan.moves.len();
        ui.horizontal(|ui| {
            if w::primary(
                ui,
                Some(icon::CHECK),
                &format!("Pindahkan {} file", format_count(count)),
                !self.busy(),
            )
            .clicked()
            {
                ask = true;
            }
            w::muted(ui, "Belum ada yang dipindahkan. Ini baru rencana.");
        });
        ui.add_space(10.0);
        let shown = plan.moves.len().min(300);
        for m in plan.moves.iter().take(shown) {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [110.0, 20.0],
                    egui::Label::new(RichText::new(&m.folder).size(12.5).color(KEEP_TEXT)),
                );
                let name = Path::new(&m.from)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| m.from.clone());
                ui.add_sized(
                    [90.0, 20.0],
                    egui::Label::new(RichText::new(format_bytes(m.size)).size(12.5).color(MUTED)),
                );
                let wdt = ui.available_width().max(80.0);
                w::path_label(ui, &name, wdt).on_hover_text(format!("{}\n→ {}", m.from, m.to));
            });
        }
        if plan.moves.len() > shown {
            w::muted(
                ui,
                &format!(
                    "… dan {} file lain.",
                    format_count(plan.moves.len() - shown)
                ),
            );
        }
        if ask {
            self.confirm = Some(Confirm::Tidy {
                folder,
                files: count,
            });
        }
    }

    // ---------------- Dialog konfirmasi ----------------

    fn show_confirm(&mut self, ctx: &egui::Context) {
        let Some(confirm) = self.confirm.clone() else {
            return;
        };
        let mut decision: Option<bool> = None;
        let modal = egui::Modal::new(egui::Id::new("confirm"))
            .backdrop_color(Color32::from_black_alpha(90))
            .frame(
                egui::Frame::new()
                    .fill(SURFACE)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(22))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 10],
                        blur: 32,
                        spread: 0,
                        color: Color32::from_black_alpha(60),
                    }),
            )
            .show(ctx, |ui| {
                ui.set_width(520.0);
                let (title, lines, paths, is_bin): (String, Vec<String>, Vec<String>, bool) = match &confirm {
                    Confirm::Duplicates { requests, files, bytes, .. } => (
                        format!("Kirim {} salinan ke Recycle Bin?", format_count(*files)),
                        vec![
                            format!("{} dari {} grup duplikat.", format_bytes(*bytes), requests.len()),
                            "Setiap salinan dicek ulang dengan hash penuh sebelum dihapus. Minimal satu salinan per grup selalu disimpan.".to_string(),
                        ],
                        requests.iter().flat_map(|(_, _, r)| r.iter().cloned()).collect(),
                        true,
                    ),
                    Confirm::Paths { paths, bytes, note, .. } => (
                        format!("Kirim {} file ke Recycle Bin?", format_count(paths.len())),
                        vec![format!("Total {}.", format_bytes(*bytes)), note.to_string()],
                        paths.clone(),
                        true,
                    ),
                    Confirm::Clean { files, bytes, days, .. } => (
                        format!("Kirim {} file temp/cache ke Recycle Bin?", format_count(*files)),
                        vec![
                            format!("Total {}. Hanya file lebih tua dari {} hari.", format_bytes(*bytes), days),
                            "File yang sedang dipakai dilewati.".to_string(),
                        ],
                        Vec::new(),
                        true,
                    ),
                    Confirm::Tidy { folder, files } => (
                        format!("Pindahkan {} file ke subfolder?", format_count(*files)),
                        vec!["Subfolder tidak disentuh. Bisa dibatalkan dengan Undo perapian terakhir.".to_string()],
                        vec![folder.clone()],
                        false,
                    ),
                };
                ui.label(RichText::new(title).font(semibold(18.0)).color(TEXT));
                ui.add_space(8.0);
                for l in &lines {
                    ui.add(egui::Label::new(RichText::new(l).size(13.5).color(MUTED)).wrap());
                }
                if !paths.is_empty() {
                    ui.add_space(10.0);
                    egui::Frame::new()
                        .fill(SUNKEN)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for p in paths.iter().take(6) {
                                ui.add(egui::Label::new(RichText::new(p).font(mono(12.0)).color(TEXT)).truncate())
                                    .on_hover_text(p);
                            }
                            if paths.len() > 6 {
                                ui.label(RichText::new(format!("… dan {} lainnya", paths.len() - 6)).size(12.0).color(MUTED));
                            }
                        });
                }
                if is_bin {
                    ui.add_space(8.0);
                    ui.label(RichText::new("File masih bisa dipulihkan dari Recycle Bin.").size(12.5).color(MUTED));
                }
                ui.add_space(18.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let yes = if is_bin {
                        w::bin_button(ui, "Ya, kirim ke Recycle Bin", true)
                    } else {
                        w::primary(ui, Some(icon::CHECK), "Ya, pindahkan", true)
                    };
                    if yes.clicked() {
                        decision = Some(true);
                    }
                    if w::secondary(ui, None, "Batal", true).clicked() {
                        decision = Some(false);
                    }
                });
            });
        if modal.should_close() && decision.is_none() {
            decision = Some(false);
        }

        match decision {
            Some(true) => {
                self.confirm = None;
                match confirm {
                    Confirm::Duplicates {
                        owner, requests, ..
                    } => {
                        self.start(
                            ctx,
                            "Memeriksa dan mengirim ke Recycle Bin",
                            None,
                            move || {
                                let reqs: Vec<DuplicateRequest> = requests
                                    .into_iter()
                                    .map(|(group_id, files, remove)| DuplicateRequest {
                                        group_id,
                                        files,
                                        remove,
                                    })
                                    .collect();
                                JobMsg::Trash(owner, ops::trash_duplicates(&reqs))
                            },
                        );
                    }
                    Confirm::Paths { owner, paths, .. } => {
                        self.start(ctx, "Mengirim ke Recycle Bin", None, move || {
                            JobMsg::Trash(owner, ops::trash_paths(&paths))
                        });
                    }
                    Confirm::Clean { ids, days, .. } => {
                        self.start(ctx, "Membersihkan temp dan cache", None, move || {
                            JobMsg::Clean(clean::run(days, true, Some(&ids.join(","))))
                        });
                    }
                    Confirm::Tidy { folder, .. } => {
                        let p = PathBuf::from(folder);
                        self.start(ctx, "Memindahkan file", None, move || {
                            JobMsg::TidyApply(tidy::apply(&p))
                        });
                    }
                }
            }
            Some(false) => {
                self.confirm = None;
                self.say("Dibatalkan. Tidak ada file yang diubah.", false);
            }
            None => {}
        }
    }

    // ---------------- Kerangka ----------------

    fn rail(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("rail")
            .exact_width(220.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(RAIL)
                    .inner_margin(egui::Margin::symmetric(12, 18)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("diskpilot")
                            .font(semibold(20.0))
                            .color(Color32::WHITE),
                    );
                });
                ui.add_space(20.0);
                let items = [
                    (Page::Scan, icon::SCAN, "Pindai"),
                    (Page::Compare, icon::COMPARE, "Bandingkan"),
                    (Page::Apps, icon::APPS, "Aplikasi"),
                    (Page::Clean, icon::CLEAN, "Bersihkan"),
                    (Page::Tidy, icon::TIDY, "Rapikan"),
                ];
                for (page, glyph, label) in items {
                    let selected = self.page == page;
                    let (rect, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let bg = if selected {
                        RAIL_ACTIVE
                    } else if resp.hovered() {
                        RAIL_HOVER
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
                    let ink = if selected { Color32::WHITE } else { RAIL_TEXT };
                    ui.painter().text(
                        egui::pos2(rect.left() + 14.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        glyph,
                        egui::FontId::new(16.0, egui::FontFamily::Name(ICONS.into())),
                        ink,
                    );
                    ui.painter().text(
                        egui::pos2(rect.left() + 42.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        if selected { semibold(14.5) } else { body(14.5) },
                        ink,
                    );
                    if resp.clicked() {
                        self.page = page;
                    }
                    ui.add_space(2.0);
                }

                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(format!(
                            "v{} · portable · offline",
                            env!("CARGO_PKG_VERSION")
                        ))
                        .size(11.5)
                        .color(RAIL_MUTED),
                    );
                    ui.add_space(12.0);
                    let drives: Vec<DriveInfo> = self
                        .drives
                        .iter()
                        .filter(|d| d.kind == "lokal" || d.kind == "lepasan")
                        .cloned()
                        .collect();
                    for d in drives.iter().rev() {
                        let used = d.total_bytes.saturating_sub(d.free_bytes);
                        let frac = if d.total_bytes > 0 {
                            used as f32 / d.total_bytes as f32
                        } else {
                            0.0
                        };
                        ui.label(
                            RichText::new(format!("{} bebas", format_bytes(d.free_bytes)))
                                .size(11.5)
                                .color(RAIL_MUTED),
                        );
                        w::meter(
                            ui,
                            frac,
                            ui.available_width(),
                            RAIL_TRACK,
                            if frac > 0.9 { RAIL_WARN } else { RAIL_TEXT },
                        );
                        ui.label(
                            RichText::new(format!(
                                "{}  {}",
                                d.root.trim_end_matches('\\'),
                                if d.label.is_empty() {
                                    ""
                                } else {
                                    d.label.as_str()
                                }
                            ))
                            .size(12.5)
                            .color(RAIL_TEXT),
                        );
                        ui.add_space(8.0);
                    }
                });
            });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status")
            .exact_height(40.0)
            .frame(
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0_f32, HAIRLINE))
                    .inner_margin(egui::Margin::symmetric(16, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if let Some(job) = &self.job {
                        ui.spinner();
                        let secs = job.started.elapsed().as_secs_f64();
                        match &job.progress {
                            Some(p) => {
                                let phase = p.phase();
                                ui.label(
                                    RichText::new(phase.label())
                                        .font(semibold(13.5))
                                        .color(TEXT),
                                );
                                let files = p.files.load(Ordering::Relaxed);
                                let bytes = p.bytes.load(Ordering::Relaxed);
                                ui.label(
                                    RichText::new(format!(
                                        "{} file · {} · {}",
                                        format_count(files),
                                        format_bytes(bytes),
                                        format_duration(secs)
                                    ))
                                    .size(13.0)
                                    .color(MUTED),
                                );
                                let total = p.total.load(Ordering::Relaxed);
                                if total > 0 && phase != Phase::Walking {
                                    let done = p.done.load(Ordering::Relaxed).min(total);
                                    ui.add(
                                        egui::ProgressBar::new(done as f32 / total as f32)
                                            .desired_width(160.0)
                                            .desired_height(8.0)
                                            .fill(KEEP),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{}/{}",
                                            format_count(done),
                                            format_count(total)
                                        ))
                                        .size(12.5)
                                        .color(MUTED),
                                    );
                                }
                                let cancel_w = 110.0;
                                let path_w = (ui.available_width() - cancel_w).max(0.0);
                                if path_w > 60.0 {
                                    ui.add_sized(
                                        [path_w, 20.0],
                                        egui::Label::new(
                                            RichText::new(p.current())
                                                .font(mono(12.0))
                                                .color(FAINT),
                                        )
                                        .truncate(),
                                    );
                                }
                                if p.is_cancelled() {
                                    ui.label(RichText::new("Membatalkan…").color(MUTED));
                                } else if w::secondary(ui, Some(icon::CANCEL), "Batalkan", true)
                                    .clicked()
                                {
                                    p.cancel();
                                }
                            }
                            None => {
                                ui.label(
                                    RichText::new(format!(
                                        "{} · {}",
                                        job.label,
                                        format_duration(secs)
                                    ))
                                    .font(semibold(13.5))
                                    .color(TEXT),
                                );
                            }
                        }
                    } else if let Some((msg, err)) = &self.message {
                        let (g, c) = if *err {
                            (icon::WARNING, DANGER)
                        } else {
                            (icon::CHECK, KEEP)
                        };
                        ui.label(w::icon_text(g, 14.0, c));
                        ui.add(
                            egui::Label::new(RichText::new(msg).size(13.5).color(if *err {
                                DANGER
                            } else {
                                TEXT
                            }))
                            .truncate(),
                        );
                        if self.message_details
                            && w::secondary(ui, None, "Lihat rincian", true).clicked()
                        {
                            self.show_failures = true;
                        }
                    } else {
                        ui.label(w::icon_text(icon::INFO, 14.0, FAINT));
                        ui.label(
                            RichText::new(
                                "Siap. Tidak ada file yang diubah sampai Anda mengonfirmasi.",
                            )
                            .size(13.5)
                            .color(MUTED),
                        );
                    }
                });
            });
    }

    /// Baki aksi di bawah daftar hasil: jumlah terpilih, pita, dan tombol kirim.
    fn selection_tray(&mut self, ctx: &egui::Context) {
        let owner = match self.page {
            Page::Scan if self.scan_report.is_some() => Owner::Scan,
            Page::Compare if self.cmp_report.is_some() => Owner::Compare,
            _ => return,
        };
        let (view, exact, similar, largest, visual) = self.view_and_lists(owner);
        let (count, bytes, total_waste, invalid) = match view.tab {
            ResultTab::Exact => {
                let mut c = 0usize;
                let mut b = 0u64;
                let mut bad: Option<String> = None;
                for g in exact {
                    let n = g
                        .files
                        .iter()
                        .filter(|f| view.checked_exact.contains(*f))
                        .count();
                    if n > 0 {
                        c += n;
                        b += g.size * n as u64;
                        if n >= g.files.len() && bad.is_none() {
                            bad = Some(g.id.clone());
                        }
                    }
                }
                (c, b, exact.iter().map(|g| g.waste_bytes).sum::<u64>(), bad)
            }
            ResultTab::Similar => {
                let mut c = 0;
                let mut b = 0;
                let mut t = 0;
                for f in similar.iter().flat_map(|g| g.files.iter()) {
                    t += f.size;
                    if view.checked_similar.contains(&f.path) {
                        c += 1;
                        b += f.size;
                    }
                }
                (c, b, t, None)
            }
            ResultTab::Visual => {
                let mut c = 0;
                let mut b = 0;
                let mut t = 0;
                let mut bad: Option<String> = None;
                for g in visual {
                    let mut n = 0;
                    for (i, f) in g.files.iter().enumerate() {
                        if i > 0 {
                            t += f.size;
                        }
                        if view.checked_visual.contains(&f.path) {
                            n += 1;
                            b += f.size;
                        }
                    }
                    c += n;
                    if n > 0 && n >= g.files.len() && bad.is_none() {
                        bad = Some(g.id.clone());
                    }
                }
                (c, b, t, bad)
            }
            ResultTab::Largest => {
                let mut c = 0;
                let mut b = 0;
                let mut t = 0;
                for f in largest {
                    t += f.size;
                    if view.checked_largest.contains(&f.path) {
                        c += 1;
                        b += f.size;
                    }
                }
                (c, b, t, None)
            }
        };
        if count == 0 {
            return;
        }
        let busy = self.busy();
        let mut send = false;
        let mut clear = false;
        egui::TopBottomPanel::bottom("tray")
            .exact_height(56.0)
            .frame(
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0_f32, HAIRLINE))
                    .inner_margin(egui::Margin::symmetric(24, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(format!("{} file → Recycle Bin", format_count(count)))
                            .font(semibold(14.5))
                            .color(TEXT),
                    );
                    ui.label(
                        RichText::new(format_bytes(bytes))
                            .font(semibold(14.5))
                            .color(BIN_TEXT),
                    );
                    if let Some(id) = &invalid {
                        ui.label(w::icon_text(icon::WARNING, 14.0, DANGER));
                        ui.label(
                            RichText::new(format!("{}: semua salinan dicentang, sisakan satu", id))
                                .size(13.0)
                                .color(DANGER),
                        );
                    }
                    w::right_aligned(ui, |ui| {
                        if w::bin_button(ui, "Kirim ke Recycle Bin", !busy && invalid.is_none())
                            .clicked()
                        {
                            send = true;
                        }
                        if w::secondary(ui, None, "Batal pilih", true).clicked() {
                            clear = true;
                        }
                        let frac = if total_waste > 0 {
                            bytes as f32 / total_waste as f32
                        } else {
                            0.0
                        };
                        let wdt = (ui.available_width() - 24.0).clamp(60.0, 320.0);
                        w::meter(ui, frac, wdt, SUNKEN, BIN);
                    });
                });
            });
        if send {
            self.ask_trash_checked(owner);
        }
        if clear {
            let view = match owner {
                Owner::Scan => &mut self.scan_view,
                Owner::Compare => &mut self.cmp_view,
            };
            view.checked_mut().clear();
        }
    }
}

thread_local! {
    static COPY_REQUEST: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Buang file yang sudah dipindahkan dari laporan. Grup dengan kurang dari 2 file hilang.
fn prune(
    exact: &mut Vec<ExactGroup>,
    similar: &mut Vec<SimilarGroup>,
    largest: Option<&mut Vec<LargeFile>>,
    visual: Option<&mut Vec<VisualGroup>>,
    moved: &HashSet<String>,
) {
    if moved.is_empty() {
        return;
    }
    for g in exact.iter_mut() {
        let mut files = Vec::with_capacity(g.files.len());
        let mut modified = Vec::with_capacity(g.files.len());
        for (i, f) in g.files.iter().enumerate() {
            if !moved.contains(f) {
                files.push(f.clone());
                modified.push(g.modified.get(i).copied().unwrap_or(0));
            }
        }
        g.files = files;
        g.modified = modified;
        g.waste_bytes = g
            .size
            .saturating_mul(g.files.len().saturating_sub(1) as u64);
    }
    exact.retain(|g| g.files.len() >= 2);
    for g in similar.iter_mut() {
        g.files.retain(|f| !moved.contains(&f.path));
    }
    similar.retain(|g| g.files.len() >= 2);
    if let Some(l) = largest {
        l.retain(|f| !moved.contains(&f.path));
    }
    if let Some(v) = visual {
        for g in v.iter_mut() {
            g.files.retain(|f| !moved.contains(&f.path));
        }
        v.retain(|g| g.files.len() >= 2);
    }
}

/// Pilih otomatis salinan yang dikirim ke Recycle Bin: sisakan satu per grup menurut aturan.
/// File di folder sistem selalu disimpan dan tidak pernah dicentang.
fn auto_select(groups: &[&ExactGroup], rule: KeepRule, checked: &mut HashSet<String>) -> usize {
    let mut n = 0;
    for g in groups {
        let protected: Vec<bool> = g
            .files
            .iter()
            .map(|f| protected_reason(f).is_some())
            .collect();
        let keeper = if let Some(i) = protected.iter().position(|&p| p) {
            i
        } else {
            let idx: Vec<usize> = (0..g.files.len()).collect();
            let m = |i: usize| g.modified.get(i).copied().unwrap_or(0);
            match rule {
                KeepRule::Oldest => *idx
                    .iter()
                    .min_by_key(|&&i| (m(i), g.files[i].len()))
                    .unwrap_or(&0),
                KeepRule::Newest => *idx
                    .iter()
                    .max_by_key(|&&i| (m(i), std::cmp::Reverse(g.files[i].len())))
                    .unwrap_or(&0),
                KeepRule::ShortestPath => *idx
                    .iter()
                    .min_by_key(|&&i| (g.files[i].len(), g.files[i].clone()))
                    .unwrap_or(&0),
                KeepRule::LongestPath => {
                    *idx.iter().max_by_key(|&&i| g.files[i].len()).unwrap_or(&0)
                }
            }
        };
        for (i, f) in g.files.iter().enumerate() {
            if i == keeper || protected[i] {
                checked.remove(f);
            } else if checked.insert(f.clone()) {
                n += 1;
            }
        }
    }
    n
}

/// Daftar hasil: tab Duplikat persis / Serupa / File terbesar, dengan saring, urut, dan halaman.
#[allow(clippy::too_many_arguments)]
fn results_view(
    ui: &mut egui::Ui,
    view: &mut ResultsView,
    exact: &[ExactGroup],
    similar: &[SimilarGroup],
    largest: Option<&[LargeFile]>,
    visual: Option<&[VisualGroup]>,
    roots: Option<&[String]>,
    busy: bool,
) -> Vec<Action> {
    let mut actions = Vec::new();
    if (view.tab == ResultTab::Visual && visual.is_none())
        || (view.tab == ResultTab::Largest && largest.is_none())
    {
        view.tab = ResultTab::Exact;
    }

    if let Some(t) = &view.last_trash
        && !t.failed.is_empty()
    {
        let mut dismiss = false;
        egui::Frame::new()
            .fill(DANGER_BG)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(w::icon_text(icon::WARNING, 14.0, DANGER));
                    ui.label(
                        RichText::new(format!(
                            "{} file tidak dikirim ke Recycle Bin.",
                            format_count(t.failed.len())
                        ))
                        .font(semibold(13.5))
                        .color(DANGER),
                    );
                    w::right_aligned(ui, |ui| {
                        if w::icon_button(ui, icon::CANCEL, "Tutup", true) {
                            dismiss = true;
                        }
                    });
                });
                egui::CollapsingHeader::new(RichText::new("Rincian").size(13.0).color(DANGER))
                    .id_salt("trash_fail")
                    .show(ui, |ui| {
                        for f in t.failed.iter().take(50) {
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [260.0, 20.0],
                                    egui::Label::new(
                                        RichText::new(&f.reason).size(12.5).color(DANGER),
                                    )
                                    .truncate(),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&f.path).font(mono(12.0)).color(TEXT),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&f.path);
                            });
                        }
                    });
            });
        ui.add_space(8.0);
        if dismiss {
            view.last_trash = None;
        }
    }

    let mut tabs = vec![
        (ResultTab::Exact, "Duplikat persis", exact.len()),
        (ResultTab::Similar, "Serupa", similar.len()),
    ];
    if let Some(v) = visual {
        tabs.push((ResultTab::Visual, "Foto mirip", v.len()));
    }
    if let Some(l) = largest {
        tabs.push((ResultTab::Largest, "File terbesar", l.len()));
    }
    w::result_tabs(ui, &mut view.tab, &tabs);
    ui.add_space(10.0);

    // Bilah alat
    let filter = view.filter.trim().to_lowercase();
    ui.horizontal(|ui| {
        ui.label(w::icon_text(icon::FILTER, 14.0, MUTED));
        let resp = ui.add(
            egui::TextEdit::singleline(&mut view.filter)
                .hint_text("Saring path atau ID grup")
                .desired_width(260.0)
                .margin(egui::vec2(8.0, 6.0)),
        );
        if resp.changed() {
            view.page_exact = 0;
            view.page_similar = 0;
            view.page_largest = 0;
            view.page_visual = 0;
        }
        if view.tab == ResultTab::Exact {
            ui.add_space(8.0);
            egui::ComboBox::from_id_salt("sort")
                .selected_text(match view.sort {
                    SortKey::Waste => "Urut: paling boros",
                    SortKey::Size => "Urut: ukuran file",
                    SortKey::Count => "Urut: jumlah salinan",
                    SortKey::Path => "Urut: path",
                })
                .width(180.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut view.sort, SortKey::Waste, "Paling boros");
                    ui.selectable_value(&mut view.sort, SortKey::Size, "Ukuran file");
                    ui.selectable_value(&mut view.sort, SortKey::Count, "Jumlah salinan");
                    ui.selectable_value(&mut view.sort, SortKey::Path, "Path");
                });
        }
        w::right_aligned(ui, |ui| {
            if w::secondary(ui, Some(icon::SAVE), "Ekspor CSV", true).clicked() {
                actions.push(Action::Export);
            }
        });
    });
    ui.add_space(8.0);

    match view.tab {
        ResultTab::Exact => {
            let mut list: Vec<&ExactGroup> = exact
                .iter()
                .filter(|g| {
                    filter.is_empty()
                        || g.id.to_lowercase().contains(&filter)
                        || g.files.iter().any(|f| f.to_lowercase().contains(&filter))
                })
                .collect();
            match view.sort {
                SortKey::Waste => {}
                SortKey::Size => list.sort_by_key(|g| std::cmp::Reverse(g.size)),
                SortKey::Count => list.sort_by(|a, b| {
                    b.files
                        .len()
                        .cmp(&a.files.len())
                        .then(b.waste_bytes.cmp(&a.waste_bytes))
                }),
                SortKey::Path => list.sort_by(|a, b| a.files.first().cmp(&b.files.first())),
            }

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Pilih otomatis: sisakan")
                        .size(13.0)
                        .color(MUTED),
                );
                egui::ComboBox::from_id_salt("keep_rule")
                    .selected_text(view.keep_rule.label())
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for r in [
                            KeepRule::Oldest,
                            KeepRule::Newest,
                            KeepRule::ShortestPath,
                            KeepRule::LongestPath,
                        ] {
                            ui.selectable_value(&mut view.keep_rule, r, r.label());
                        }
                    });
                let scope = if filter.is_empty() {
                    format!("Terapkan ke {} grup", format_count(list.len()))
                } else {
                    format!("Terapkan ke {} grup tersaring", format_count(list.len()))
                };
                if w::secondary(ui, Some(icon::CHECK), &scope, !list.is_empty()).clicked() {
                    auto_select(&list, view.keep_rule, &mut view.checked_exact);
                }
            });
            ui.add_space(6.0);

            if exact.is_empty() {
                w::empty_state(
                    ui,
                    icon::CHECK,
                    "Tidak ada duplikat persis",
                    "Tidak ada file dengan isi yang sama di lokasi ini.",
                );
                return actions;
            }
            if list.is_empty() {
                if w::empty_state_action(
                    ui,
                    icon::FILTER,
                    "Tidak ada yang cocok",
                    &format!("Tidak ada hasil untuk \"{}\".", view.filter.trim()),
                    "Hapus saringan",
                ) {
                    view.filter.clear();
                }
                return actions;
            }
            let pages = list.len().div_ceil(GROUPS_PER_PAGE);
            view.page_exact = view.page_exact.min(pages.saturating_sub(1));
            let start = view.page_exact * GROUPS_PER_PAGE;
            let slice = &list[start..(start + GROUPS_PER_PAGE).min(list.len())];
            let max_total = slice
                .iter()
                .map(|g| g.size * g.files.len() as u64)
                .max()
                .unwrap_or(1)
                .max(1);
            let cols = Cols::new(ui.available_width(), roots.is_some());
            table_header(ui, &cols, roots.map(|_| "Lokasi"));
            for g in slice {
                exact_group(ui, view, g, &cols, max_total, roots, busy, &mut actions);
            }
            ui.add_space(8.0);
            w::pager(
                ui,
                &mut view.page_exact,
                pages,
                &format!("{} grup", format_count(list.len())),
            );
        }
        ResultTab::Similar => {
            let list: Vec<&SimilarGroup> = similar
                .iter()
                .filter(|g| {
                    filter.is_empty()
                        || g.id.to_lowercase().contains(&filter)
                        || g.label.to_lowercase().contains(&filter)
                        || g.files
                            .iter()
                            .any(|f| f.path.to_lowercase().contains(&filter))
                })
                .collect();
            w::muted(
                ui,
                "Tidak identik: versi atau isinya berbeda. Periksa sendiri sebelum menghapus.",
            );
            ui.add_space(4.0);
            if similar.is_empty() {
                w::empty_state(
                    ui,
                    icon::CHECK,
                    "Tidak ada file serupa",
                    "Tidak ada file atau aplikasi yang terlihat sama beda versi.",
                );
                return actions;
            }
            if list.is_empty() {
                if w::empty_state_action(
                    ui,
                    icon::FILTER,
                    "Tidak ada yang cocok",
                    &format!("Tidak ada hasil untuk \"{}\".", view.filter.trim()),
                    "Hapus saringan",
                ) {
                    view.filter.clear();
                }
                return actions;
            }
            let pages = list.len().div_ceil(GROUPS_PER_PAGE);
            view.page_similar = view.page_similar.min(pages.saturating_sub(1));
            let start = view.page_similar * GROUPS_PER_PAGE;
            let cols = Cols::new(ui.available_width(), true);
            table_header(ui, &cols, Some("Versi"));
            for g in &list[start..(start + GROUPS_PER_PAGE).min(list.len())] {
                similar_group(ui, view, g, &cols, roots, busy, &mut actions);
            }
            ui.add_space(8.0);
            w::pager(
                ui,
                &mut view.page_similar,
                pages,
                &format!("{} grup", format_count(list.len())),
            );
        }
        ResultTab::Visual => {
            let all = visual.unwrap_or(&[]);
            let list: Vec<&VisualGroup> = all
                .iter()
                .filter(|g| {
                    filter.is_empty()
                        || g.id.to_lowercase().contains(&filter)
                        || g.files
                            .iter()
                            .any(|f| f.path.to_lowercase().contains(&filter))
                })
                .collect();
            w::muted(
                ui,
                "Tampak sama, tapi isi filenya berbeda: resolusi atau kualitasnya bisa lain. Foto pertama di tiap grup beresolusi terbesar.",
            );
            ui.add_space(6.0);
            if all.is_empty() {
                w::empty_state(
                    ui,
                    icon::CHECK,
                    "Tidak ada foto mirip",
                    "Tidak ada foto yang tampak sama dengan isi file berbeda.",
                );
                return actions;
            }
            let scope = if filter.is_empty() {
                format!(
                    "Sisakan resolusi terbesar di {} grup",
                    format_count(list.len())
                )
            } else {
                format!(
                    "Sisakan resolusi terbesar di {} grup tersaring",
                    format_count(list.len())
                )
            };
            if w::secondary(ui, Some(icon::CHECK), &scope, !list.is_empty() && !busy).clicked() {
                auto_select_visual(&list, &mut view.checked_visual);
            }
            ui.add_space(6.0);
            if list.is_empty() {
                if w::empty_state_action(
                    ui,
                    icon::FILTER,
                    "Tidak ada yang cocok",
                    &format!("Tidak ada hasil untuk \"{}\".", view.filter.trim()),
                    "Hapus saringan",
                ) {
                    view.filter.clear();
                }
                return actions;
            }
            let pages = list.len().div_ceil(VISUAL_PER_PAGE);
            view.page_visual = view.page_visual.min(pages.saturating_sub(1));
            let start = view.page_visual * VISUAL_PER_PAGE;
            let cols = Cols::new(ui.available_width(), true);
            table_header(ui, &cols, Some("Resolusi"));
            for g in &list[start..(start + VISUAL_PER_PAGE).min(list.len())] {
                visual_group(ui, view, g, &cols, busy, &mut actions);
            }
            ui.add_space(8.0);
            w::pager(
                ui,
                &mut view.page_visual,
                pages,
                &format!("{} grup", format_count(list.len())),
            );
        }
        ResultTab::Largest => {
            let all = largest.unwrap_or(&[]);
            let list: Vec<&LargeFile> = all
                .iter()
                .filter(|f| filter.is_empty() || f.path.to_lowercase().contains(&filter))
                .collect();
            if all.is_empty() {
                w::empty_state(
                    ui,
                    icon::SCAN,
                    "Tidak ada data",
                    "Daftar file terbesar dibuat saat pindai.",
                );
                return actions;
            }
            if list.is_empty() {
                if w::empty_state_action(
                    ui,
                    icon::FILTER,
                    "Tidak ada yang cocok",
                    &format!("Tidak ada hasil untuk \"{}\".", view.filter.trim()),
                    "Hapus saringan",
                ) {
                    view.filter.clear();
                }
                return actions;
            }
            let pages = list.len().div_ceil(ROWS_PER_PAGE);
            view.page_largest = view.page_largest.min(pages.saturating_sub(1));
            let start = view.page_largest * ROWS_PER_PAGE;
            let cols = Cols::new(ui.available_width(), false);
            table_header(ui, &cols, None);
            let mut changes: Vec<(String, bool)> = Vec::new();
            for f in &list[start..(start + ROWS_PER_PAGE).min(list.len())] {
                let spec = RowSpec {
                    path: &f.path,
                    size: f.size,
                    modified: f.modified,
                    extra: None,
                    checked: view.checked_largest.contains(&f.path),
                    busy,
                };
                if let Some(v) = file_row(ui, &cols, spec, &mut actions) {
                    changes.push((f.path.clone(), v));
                }
            }
            for (f, v) in changes {
                if v {
                    view.checked_largest.insert(f);
                } else {
                    view.checked_largest.remove(&f);
                }
            }
            ui.add_space(8.0);
            w::pager(
                ui,
                &mut view.page_largest,
                pages,
                &format!("{} file", format_count(list.len())),
            );
        }
    }
    actions
}

/// Lebar kolom tabel hasil, dihitung dari lebar yang tersedia.
#[derive(Clone, Copy)]
struct Cols {
    check: f32,
    status: f32,
    extra: f32,
    name: f32,
    folder: f32,
    size: f32,
    date: f32,
    acts: f32,
}

const COL_GAP: f32 = 12.0;

impl Cols {
    fn new(width: f32, extra: bool) -> Self {
        let (check, status, size, date, acts) = (28.0, 104.0, 74.0, 80.0, 4.0 * 24.0 + 6.0);
        let extra_w = if extra { 96.0 } else { 0.0 };
        let gaps = if extra { 7.0 } else { 6.0 } * COL_GAP;
        let flex = (width - check - status - extra_w - size - date - acts - gaps - 8.0).max(240.0);
        Cols {
            check,
            status,
            extra: extra_w,
            name: (flex * 0.38).floor(),
            folder: (flex * 0.62).floor(),
            size,
            date,
            acts,
        }
    }
}

fn split_path(path: &str) -> (&str, &str) {
    match path.rfind(['\\', '/']) {
        Some(i) => (&path[i + 1..], &path[..i + 1]),
        None => (path, ""),
    }
}

/// Baris judul kolom.
fn table_header(ui: &mut egui::Ui, c: &Cols, extra: Option<&str>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = COL_GAP;
        ui.add_space(4.0);
        w::cell(ui, c.check, false, |_| {});
        w::cell(ui, c.status, false, |ui| w::column_label(ui, "Status"));
        if let Some(e) = extra {
            w::cell(ui, c.extra, false, |ui| w::column_label(ui, e));
        }
        w::cell(ui, c.name, false, |ui| w::column_label(ui, "Nama"));
        w::cell(ui, c.folder, false, |ui| w::column_label(ui, "Folder"));
        w::cell(ui, c.size, true, |ui| w::column_label(ui, "Ukuran"));
        w::cell(ui, c.date, false, |ui| w::column_label(ui, "Diubah"));
    });
    w::hairline(ui);
}

struct RowSpec<'a> {
    path: &'a str,
    size: u64,
    modified: i64,
    extra: Option<String>,
    checked: bool,
    busy: bool,
}

/// Satu baris file. Mengembalikan Some(nilai baru) bila kotak centang diubah.
fn file_row(
    ui: &mut egui::Ui,
    c: &Cols,
    r: RowSpec<'_>,
    actions: &mut Vec<Action>,
) -> Option<bool> {
    let locked = protected_reason(r.path);
    let hovered = w::row_background(ui, r.checked);
    let mut toggled = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = COL_GAP;
        ui.add_space(4.0);
        w::cell(ui, c.check, false, |ui| {
            let mut v = r.checked;
            if ui
                .add_enabled(
                    locked.is_none() && !r.busy,
                    egui::Checkbox::without_text(&mut v),
                )
                .on_disabled_hover_text(match locked {
                    Some(why) => format!("Dilindungi: {}", why),
                    None => "Tunggu proses selesai".to_string(),
                })
                .changed()
            {
                toggled = Some(v);
            }
        });
        w::cell(ui, c.status, false, |ui| {
            if locked.is_some() {
                w::status_cell(ui, "Dilindungi", LOCKED_TEXT, LOCKED_TEXT);
            } else if r.checked {
                w::status_cell(ui, "Ke Recycle Bin", BIN, BIN_TEXT);
            } else {
                w::status_cell(ui, "Simpan", KEEP, KEEP_TEXT);
            }
        });
        if let Some(e) = &r.extra {
            w::cell(ui, c.extra, false, |ui| {
                w::cell_text(ui, e, body(13.0), MUTED, c.extra);
            });
        }
        let (name, folder) = split_path(r.path);
        w::cell(ui, c.name, false, |ui| {
            let resp = w::cell_text(ui, name, body(13.5), TEXT, c.name);
            let resp = if visual::is_image_path(Path::new(r.path)) {
                resp.on_hover_ui(|ui| image_preview(ui, r.path))
            } else {
                resp
            };
            if resp.double_clicked() {
                // File program tidak dijalankan dari sini; tunjukkan lokasinya saja.
                if is_runnable(r.path) {
                    actions.push(Action::Reveal(r.path.to_string()));
                } else {
                    actions.push(Action::Open(r.path.to_string()));
                }
            }
        });
        w::cell(ui, c.folder, false, |ui| {
            let resp = w::link_text(
                ui,
                folder.trim_end_matches('\\'),
                body(13.0),
                MUTED,
                c.folder,
            )
            .on_hover_text(format!(
                "{}\nKlik: buka di Explorer dengan file ini terpilih",
                folder.trim_end_matches('\\')
            ));
            if resp.clicked() {
                actions.push(Action::Reveal(r.path.to_string()));
            }
        });
        w::cell(ui, c.size, true, |ui| {
            ui.label(RichText::new(format_bytes(r.size)).size(13.0).color(TEXT));
        });
        w::cell(ui, c.date, false, |ui| {
            ui.label(RichText::new(ymd(r.modified)).size(12.5).color(MUTED));
        });
        w::cell(ui, c.acts, false, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let runnable = is_runnable(r.path);
            if w::row_icon(
                ui,
                icon::OPEN_FILE,
                if runnable {
                    "File program tidak dijalankan dari sini; pakai Buka lokasi"
                } else {
                    "Buka file"
                },
                !runnable,
                hovered,
            ) {
                actions.push(Action::Open(r.path.to_string()));
            }
            if w::row_icon(ui, icon::REVEAL, "Buka lokasi di Explorer", true, hovered) {
                actions.push(Action::Reveal(r.path.to_string()));
            }
            if w::row_icon(ui, icon::COPY, "Salin path", true, hovered) {
                actions.push(Action::Copy(r.path.to_string()));
            }
            let tip = match locked {
                Some(why) => format!("Dilindungi ({}): tidak bisa dihapus dari aplikasi", why),
                None => "Kirim file ini ke Recycle Bin".to_string(),
            };
            if w::row_icon(ui, icon::DELETE, &tip, locked.is_none() && !r.busy, hovered) {
                actions.push(Action::TrashOne(r.path.to_string()));
            }
        });
    });
    toggled
}

fn root_tag_text(path: &str, roots: Option<&[String]>) -> Option<String> {
    let roots = roots?;
    Some(match root_index_of(path, roots) {
        Some(i) => format!("Lokasi {}", i + 1),
        None => "Lokasi ?".to_string(),
    })
}

/// Baris judul grup: ID, nama, jumlah salinan, dan yang bisa dihemat di kanan.
fn group_header(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    meta: &str,
    right: impl FnOnce(&mut egui::Ui),
) {
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        ui.label(RichText::new(id).font(mono(12.0)).color(FAINT));
        ui.add_space(4.0);
        let room = (ui.available_width() - 420.0).max(160.0);
        w::cell_text(ui, title, semibold(14.0), TEXT, room);
        ui.label(RichText::new(meta).size(13.0).color(MUTED));
        w::right_aligned(ui, |ui| {
            ui.add_space(4.0);
            right(ui);
        });
    });
    ui.add_space(2.0);
}

#[allow(clippy::too_many_arguments)]
fn exact_group(
    ui: &mut egui::Ui,
    view: &mut ResultsView,
    g: &ExactGroup,
    c: &Cols,
    max_total: u64,
    roots: Option<&[String]>,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    let states: Vec<bool> = g
        .files
        .iter()
        .map(|f| view.checked_exact.contains(f))
        .collect();
    let all_checked = states.iter().all(|&s| s);
    let name = g.files.first().map(|f| split_path(f).0).unwrap_or("");
    group_header(
        ui,
        &g.id,
        name,
        &format!("{} salinan × {}", g.files.len(), format_bytes(g.size)),
        |ui| {
            let total = g.size * g.files.len() as u64;
            let wdt = 140.0 * (total as f64 / max_total as f64).sqrt() as f32;
            ui.add_sized([150.0, 20.0], |ui: &mut egui::Ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    w::copy_strip(ui, &states, wdt.max(18.0));
                })
                .response
            });
            if all_checked {
                ui.label(
                    RichText::new("Sisakan minimal satu salinan")
                        .font(semibold(12.5))
                        .color(DANGER),
                );
            } else {
                ui.label(
                    RichText::new(format!("hemat {}", format_bytes(g.waste_bytes)))
                        .font(semibold(13.0))
                        .color(KEEP_TEXT),
                );
            }
        },
    );
    let mut changes: Vec<(String, bool)> = Vec::new();
    for (i, f) in g.files.iter().enumerate() {
        let spec = RowSpec {
            path: f,
            size: g.size,
            modified: g.modified.get(i).copied().unwrap_or(0),
            extra: root_tag_text(f, roots),
            checked: states[i],
            busy,
        };
        if let Some(v) = file_row(ui, c, spec, actions) {
            changes.push((f.clone(), v));
        }
    }
    for (f, v) in changes {
        if v {
            view.checked_exact.insert(f);
        } else {
            view.checked_exact.remove(&f);
        }
    }
}

fn similar_group(
    ui: &mut egui::Ui,
    view: &mut ResultsView,
    g: &SimilarGroup,
    c: &Cols,
    roots: Option<&[String]>,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    let total: u64 = g.files.iter().map(|f| f.size).sum();
    let kind = if g.kind == "produk" {
        "produk sama"
    } else {
        "nama mirip"
    };
    group_header(
        ui,
        &g.id,
        &g.label,
        &format!(
            "{} · {} file · {}",
            kind,
            g.files.len(),
            format_bytes(total)
        ),
        |ui| {
            ui.label(RichText::new(&g.note).size(12.5).color(FAINT));
        },
    );
    let mut changes: Vec<(String, bool)> = Vec::new();
    for f in &g.files {
        let version = f
            .version
            .as_deref()
            .map(|v| format!("v{}", v))
            .unwrap_or_else(|| "—".into());
        let extra = match root_tag_text(&f.path, roots) {
            Some(t) => format!("{} · {}", version, t),
            None => version,
        };
        let spec = RowSpec {
            path: &f.path,
            size: f.size,
            modified: f.modified,
            extra: Some(extra),
            checked: view.checked_similar.contains(&f.path),
            busy,
        };
        if let Some(v) = file_row(ui, c, spec, actions) {
            changes.push((f.path.clone(), v));
        }
    }
    for (f, v) in changes {
        if v {
            view.checked_similar.insert(f);
        } else {
            view.checked_similar.remove(&f);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.autoscan {
            self.autoscan = false;
            self.start_scan(ctx);
        }
        while let Ok(msg) = self.rx.try_recv() {
            self.handle(msg);
        }
        if self.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        if let Some(text) = COPY_REQUEST.with(|c| c.borrow_mut().take()) {
            ctx.copy_text(text);
        }
        let _ = self.have_icons;

        self.rail(ctx);
        self.status_bar(ctx);
        self.selection_tray(ctx);
        let content = ctx.available_rect();

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(GROUND).inner_margin(egui::Margin {
                left: 32,
                right: 28,
                top: 24,
                bottom: 8,
            }))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .id_salt(match self.page {
                        Page::Scan => "s_scan",
                        Page::Compare => "s_cmp",
                        Page::Apps => "s_apps",
                        Page::Clean => "s_clean",
                        Page::Tidy => "s_tidy",
                    })
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width().min(1320.0));
                        match self.page {
                            Page::Scan => self.page_scan(ui, ctx),
                            Page::Compare => self.page_compare(ui, ctx),
                            Page::Apps => self.page_apps(ui, ctx),
                            Page::Clean => self.page_clean(ui, ctx),
                            Page::Tidy => self.page_tidy(ui, ctx),
                        }
                        ui.add_space(16.0);
                    });
            });

        self.show_confirm(ctx);
        self.show_toast(ctx, content);
        self.show_failures_window(ctx);
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 840.0])
            .with_min_inner_size([1000.0, 640.0])
            .with_title("diskpilot")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../icon/diskpilot-256.png"))
                    .unwrap_or_default(),
            ),
        ..Default::default()
    };
    eframe::run_native(
        "diskpilot",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

thread_local! {
    /// Satu cache thumbnail untuk seluruh jendela (dipakai semua tab).
    static THUMBS: std::cell::RefCell<Thumbs> = std::cell::RefCell::new(Thumbs::default());
}

/// Thumbnail sebuah gambar: (tekstur bila sudah dimuat, gagal dimuat?).
/// Pemanggilan pertama mengantre pemuatan di latar belakang.
fn thumbnail(ctx: &egui::Context, path: &str) -> (Option<egui::TextureHandle>, bool) {
    THUMBS.with(|t| {
        let mut t = t.borrow_mut();
        t.poll(ctx);
        let tex = t.get(ctx, path).cloned();
        (tex, t.failed.contains(path))
    })
}

/// Tooltip pratinjau untuk file gambar.
fn image_preview(ui: &mut egui::Ui, path: &str) {
    let (tex, failed) = thumbnail(ui.ctx(), path);
    match tex {
        Some(t) => {
            let size = t.size_vec2();
            let scale = (THUMB_PX as f32 / size.x.max(size.y)).min(1.0);
            ui.add(egui::Image::new((t.id(), size * scale)));
        }
        None => {
            ui.label(
                RichText::new(if failed {
                    "Pratinjau tidak tersedia"
                } else {
                    "Memuat pratinjau…"
                })
                .size(12.0)
                .color(MUTED),
            );
        }
    }
    ui.label(RichText::new(path).font(mono(12.0)).color(TEXT));
}

/// Thumbnail foto yang dimuat di latar belakang, agar daftar tetap lancar.
#[derive(Default)]
struct Thumbs {
    textures: std::collections::HashMap<String, egui::TextureHandle>,
    /// Sudah diminta (sedang dimuat atau gagal).
    requested: HashSet<String>,
    failed: HashSet<String>,
    worker: Option<ThumbWorker>,
}

struct ThumbWorker {
    jobs: Sender<String>,
    done: Receiver<(String, Option<egui::ColorImage>)>,
}

impl Thumbs {
    fn worker(&mut self, ctx: &egui::Context) -> &ThumbWorker {
        self.worker.get_or_insert_with(|| {
            let (jobs, job_rx) = mpsc::channel::<String>();
            let (done_tx, done) = mpsc::channel();
            let job_rx = Arc::new(std::sync::Mutex::new(job_rx));
            for _ in 0..2 {
                let rx = job_rx.clone();
                let tx = done_tx.clone();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    loop {
                        let job = match rx.lock() {
                            Ok(r) => r.recv(),
                            Err(_) => return,
                        };
                        let Ok(path) = job else { return };
                        let img =
                            visual::thumbnail_rgba(Path::new(&path), THUMB_PX).map(|(w, h, px)| {
                                egui::ColorImage::from_rgba_unmultiplied(
                                    [w as usize, h as usize],
                                    &px,
                                )
                            });
                        if tx.send((path, img)).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                });
            }
            ThumbWorker { jobs, done }
        })
    }

    /// Ambil thumbnail yang sudah selesai dimuat lalu jadikan tekstur.
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(w) = &self.worker else { return };
        let ready: Vec<_> = w.done.try_iter().collect();
        for (path, img) in ready {
            match img {
                Some(img) => {
                    let tex = ctx.load_texture(
                        format!("thumb:{}", path),
                        img,
                        egui::TextureOptions::LINEAR,
                    );
                    self.textures.insert(path, tex);
                }
                None => {
                    self.failed.insert(path);
                }
            }
        }
    }

    fn get(&mut self, ctx: &egui::Context, path: &str) -> Option<&egui::TextureHandle> {
        if !self.requested.contains(path) {
            self.requested.insert(path.to_string());
            let _ = self.worker(ctx).jobs.send(path.to_string());
        }
        self.textures.get(path)
    }
}

/// Sisakan foto pertama (resolusi terbesar) di setiap grup, centang sisanya.
/// File di folder sistem tidak pernah dicentang.
fn auto_select_visual(groups: &[&VisualGroup], checked: &mut HashSet<String>) -> usize {
    let mut n = 0;
    for g in groups {
        for (i, f) in g.files.iter().enumerate() {
            if i == 0 || protected_reason(&f.path).is_some() {
                checked.remove(&f.path);
            } else if checked.insert(f.path.clone()) {
                n += 1;
            }
        }
    }
    n
}

/// Satu grup foto mirip: deretan pratinjau lalu baris tabel tiap file.
fn visual_group(
    ui: &mut egui::Ui,
    view: &mut ResultsView,
    g: &VisualGroup,
    c: &Cols,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    let Some(best) = g.files.first() else { return };
    let saving: u64 = g.files.iter().skip(1).map(|f| f.size).sum();
    group_header(
        ui,
        &g.id,
        split_path(&best.path).0,
        &format!("{} foto", g.files.len()),
        |ui| {
            ui.label(
                RichText::new(format!("hingga {} bisa dihemat", format_bytes(saving)))
                    .size(12.5)
                    .color(MUTED),
            );
        },
    );
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
        ui.add_space(4.0 + c.check + COL_GAP);
        for (i, f) in g.files.iter().enumerate() {
            let checked = view.checked_visual.contains(&f.path);
            if thumb_card(ui, f, i == 0, checked) {
                actions.push(Action::Open(f.path.clone()));
            }
        }
    });
    ui.add_space(6.0);
    let mut changes: Vec<(String, bool)> = Vec::new();
    for f in &g.files {
        let spec = RowSpec {
            path: &f.path,
            size: f.size,
            modified: f.modified,
            extra: Some(format!("{}×{}", f.width, f.height)),
            checked: view.checked_visual.contains(&f.path),
            busy,
        };
        if let Some(v) = file_row(ui, c, spec, actions) {
            changes.push((f.path.clone(), v));
        }
    }
    for (f, v) in changes {
        if v {
            view.checked_visual.insert(f);
        } else {
            view.checked_visual.remove(&f);
        }
    }
}

/// Pratinjau satu foto. Mengembalikan true bila diklik dua kali (buka file).
fn thumb_card(ui: &mut egui::Ui, f: &visual::VisualFile, best: bool, checked: bool) -> bool {
    const W: f32 = 168.0;
    const H: f32 = 126.0;
    let ctx = ui.ctx().clone();
    let (tex, failed) = thumbnail(&ctx, &f.path);
    let mut open = false;
    ui.vertical(|ui| {
        ui.set_width(W);
        ui.spacing_mut().item_spacing.y = 4.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(W, H), Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(4), SUNKEN);
        match &tex {
            Some(t) => {
                let size = t.size_vec2();
                let scale = (W / size.x).min(H / size.y);
                let img_rect = egui::Rect::from_center_size(rect.center(), size * scale);
                painter.image(
                    t.id(),
                    img_rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if failed {
                        "Tanpa pratinjau"
                    } else {
                        "Memuat…"
                    },
                    body(12.0),
                    FAINT,
                );
            }
        }
        let (stroke_w, stroke_c) = if checked {
            (2.0_f32, BIN)
        } else if resp.hovered() {
            (1.0, BORDER)
        } else {
            (1.0, HAIRLINE)
        };
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(stroke_w, stroke_c),
            egui::StrokeKind::Inside,
        );
        if resp.double_clicked() {
            open = true;
        }
        resp.on_hover_ui(|ui| {
            image_preview(ui, &f.path);
            ui.label(
                RichText::new(format!(
                    "{}×{} · {} · klik dua kali untuk membuka",
                    f.width,
                    f.height,
                    format_bytes(f.size)
                ))
                .size(12.0)
                .color(MUTED),
            );
        });
        let caption = if best {
            "Resolusi terbesar".to_string()
        } else {
            format!("Mirip {}%", f.similarity)
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                RichText::new(caption)
                    .size(12.0)
                    .color(if best { KEEP_TEXT } else { MUTED }),
            );
            if checked {
                ui.label(RichText::new("· Ke Recycle Bin").size(12.0).color(BIN_TEXT));
            }
        });
    });
    open
}
