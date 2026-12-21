//! Komponen kecil yang dipakai di semua halaman.

use super::theme::*;
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontFamily, Layout, Rect, RichText, Sense, Stroke, Ui, Vec2,
};

/// Kode ikon Segoe Fluent Icons / Segoe MDL2 Assets.
pub mod icon {
    pub const SCAN: &str = "\u{E721}";
    pub const COMPARE: &str = "\u{E8AB}";
    pub const APPS: &str = "\u{E71D}";
    pub const CLEAN: &str = "\u{E75C}";
    pub const TIDY: &str = "\u{E8CB}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const OPEN_FILE: &str = "\u{E8E5}";
    pub const REVEAL: &str = "\u{E838}";
    pub const COPY: &str = "\u{E8C8}";
    pub const DELETE: &str = "\u{E74D}";
    pub const CANCEL: &str = "\u{E711}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const SAVE: &str = "\u{E74E}";
    pub const UNDO: &str = "\u{E7A7}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const INFO: &str = "\u{E946}";
    pub const CHECK: &str = "\u{E73E}";
    pub const FILTER: &str = "\u{E71C}";
    pub const PLAY: &str = "\u{E768}";
}

pub fn icon_text(glyph: &str, size: f32, color: Color32) -> RichText {
    RichText::new(glyph)
        .family(FontFamily::Name(ICONS.into()))
        .size(size)
        .color(color)
}

/// Judul halaman dan satu baris penjelasan.
pub fn page_header(ui: &mut Ui, title: &str, desc: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        ui.label(RichText::new(title).font(semibold(20.0)).color(TEXT));
        if !desc.is_empty() {
            ui.label(RichText::new(desc).size(13.0).color(MUTED));
        }
    });
    ui.add_space(14.0);
}

pub fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(MUTED));
}

pub fn hairline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, HAIRLINE);
}

#[allow(clippy::too_many_arguments)]
fn button_with(
    ui: &mut Ui,
    glyph: Option<&str>,
    text: &str,
    fill: Color32,
    hover: Color32,
    ink: Color32,
    stroke: Stroke,
    enabled: bool,
) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    let font = semibold(13.5);
    // Tombol teks saja: kata kerjanya sudah menjelaskan aksi. Ikon hanya di baris tabel dan rel.
    let glyph: Option<&str> = glyph.filter(|_| false);
    if let Some(g) = glyph {
        job.append(
            g,
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::new(14.0, FontFamily::Name(ICONS.into())),
                color: ink,
                valign: Align::Center,
                ..Default::default()
            },
        );
        job.append(
            text,
            8.0,
            egui::TextFormat {
                font_id: font,
                color: ink,
                valign: Align::Center,
                ..Default::default()
            },
        );
    } else {
        job.append(
            text,
            0.0,
            egui::TextFormat {
                font_id: font,
                color: ink,
                ..Default::default()
            },
        );
    }
    let id = ui.next_auto_id();
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let btn = egui::Button::new(job)
        .fill(if hovered && enabled { hover } else { fill })
        .stroke(stroke)
        .corner_radius(CornerRadius::same(4))
        .min_size(Vec2::new(0.0, 30.0));
    ui.add_enabled(enabled, btn)
}

/// Tombol aksi utama (hijau rel). Bukan untuk menghapus.
pub fn primary(ui: &mut Ui, glyph: Option<&str>, text: &str, enabled: bool) -> egui::Response {
    button_with(
        ui,
        glyph,
        text,
        PRIMARY,
        PRIMARY_HOVER,
        Color32::WHITE,
        Stroke::NONE,
        enabled,
    )
}

/// Tombol kirim ke Recycle Bin (kuning, hanya untuk aksi itu).
pub fn bin_button(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    button_with(
        ui,
        Some(icon::DELETE),
        text,
        BIN,
        BIN_HOVER,
        BIN_INK,
        Stroke::NONE,
        enabled,
    )
}

/// Tombol sekunder bergaris.
pub fn secondary(ui: &mut Ui, glyph: Option<&str>, text: &str, enabled: bool) -> egui::Response {
    button_with(
        ui,
        glyph,
        text,
        SURFACE,
        SUNKEN,
        TEXT,
        Stroke::new(1.0_f32, BORDER),
        enabled,
    )
}

/// Tombol ikon kecil tanpa bingkai, dengan tooltip.
pub fn icon_button(ui: &mut Ui, glyph: &str, tip: &str, enabled: bool) -> bool {
    let btn = egui::Button::new(icon_text(
        glyph,
        14.0,
        if enabled { MUTED } else { HAIRLINE },
    ))
    .frame(false)
    .min_size(Vec2::new(28.0, 26.0));
    ui.add_enabled(enabled, btn)
        .on_hover_text(tip)
        .on_disabled_hover_text(tip)
        .clicked()
}

/// Ringkasan satu baris: "120 file · 126 MB · 60 grup duplikat". Angka tebal, label biasa.
pub fn stat_row(ui: &mut Ui, items: &[(String, &str)]) {
    let mut job = egui::text::LayoutJob::default();
    for (i, (value, label)) in items.iter().enumerate() {
        if i > 0 {
            job.append(
                "   ·   ",
                0.0,
                egui::TextFormat {
                    font_id: body(13.5),
                    color: FAINT,
                    ..Default::default()
                },
            );
        }
        job.append(
            value,
            0.0,
            egui::TextFormat {
                font_id: semibold(13.5),
                color: TEXT,
                ..Default::default()
            },
        );
        job.append(
            label,
            5.0,
            egui::TextFormat {
                font_id: body(13.5),
                color: MUTED,
                ..Default::default()
            },
        );
    }
    job.wrap.max_width = ui.available_width();
    ui.add_space(2.0);
    ui.label(job);
    ui.add_space(4.0);
}

/// Pita skala: tiap salinan satu segmen, panjang total sebanding dengan byte grup.
/// Hijau = disimpan, kuning = menuju Recycle Bin.
pub fn copy_strip(ui: &mut Ui, states: &[bool], width: f32) {
    let width = width.max(18.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 10.0), Sense::hover());
    let n = states.len().max(1) as f32;
    let gap = if width / n > 6.0 { 2.0 } else { 0.0 };
    let seg = (width - gap * (n - 1.0)) / n;
    for (i, &removing) in states.iter().enumerate() {
        let x = rect.left() + i as f32 * (seg + gap);
        let r = Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(seg.max(1.0), 10.0));
        ui.painter()
            .rect_filled(r, CornerRadius::same(2), if removing { BIN } else { KEEP });
    }
}

/// Path dalam huruf monospace, dipotong bila terlalu panjang, path lengkap di tooltip.
pub fn path_label(ui: &mut Ui, path: &str, width: f32) -> egui::Response {
    // Rata kiri dalam kolom selebar `width`, terpotong bila terlalu panjang,
    // supaya path di setiap baris mulai di posisi yang sama.
    let width = width.max(80.0);
    ui.allocate_ui_with_layout(
        egui::vec2(width, 22.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_width(width);
            let font = mono(13.0);
            let char_w = ui.fonts(|f| f.glyph_width(&font, '0')).max(1.0);
            let shown = middle_ellipsis(path, (width / char_w).floor() as usize);
            ui.add(
                egui::Label::new(RichText::new(shown).font(font).color(TEXT))
                    .truncate()
                    .sense(Sense::click()),
            )
        },
    )
    .inner
    .on_hover_text(path)
}

/// Potong path di tengah agar nama file di ujung tetap terbaca:
/// `C:\Users\…\uji\c\film - Copy.mkv`.
pub fn middle_ellipsis(path: &str, max_chars: usize) -> String {
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= max_chars || max_chars < 8 {
        return path.to_string();
    }
    let budget = max_chars - 1; // satu karakter untuk "…"
    let name_start = chars
        .iter()
        .rposition(|&c| c == '\\' || c == '/')
        .map(|i| i + 1)
        .unwrap_or(0);
    let name_len = chars.len() - name_start;
    // Ekor minimal: nama file lengkap (ditambah pemisah), tapi tidak lebih dari 2/3 ruang.
    let tail = (name_len + 1).min(budget * 2 / 3).max(budget / 3);
    let head = budget - tail;
    let mut out: String = chars[..head].iter().collect();
    out.push('…');
    out.extend(&chars[chars.len() - tail..]);
    out
}

// ---------------------------------------------------------------------------
// Tabel
// ---------------------------------------------------------------------------

pub const ROW_H: f32 = 28.0;

/// Sel tabel selebar `width`, isi rata kiri (atau kanan) dan di tengah vertikal.
pub fn cell<R>(ui: &mut Ui, width: f32, right: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let layout = if right {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    ui.allocate_ui_with_layout(Vec2::new(width, ROW_H), layout, |ui| {
        ui.set_min_size(Vec2::new(width, ROW_H));
        ui.set_max_width(width);
        add(ui)
    })
    .inner
}

/// Potong teks di tengah sampai muat di `width` piksel dengan font proporsional.
pub fn fit_middle(ui: &Ui, text: &str, font: &egui::FontId, width: f32) -> String {
    let measure =
        |t: &str| ui.fonts(|f| f.layout_no_wrap(t.to_string(), font.clone(), TEXT).size().x);
    if measure(text) <= width {
        return text.to_string();
    }
    let n = text.chars().count();
    let (mut lo, mut hi) = (8usize, n);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if measure(&middle_ellipsis(text, mid)) <= width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    middle_ellipsis(text, lo)
}

/// Label teks di sel: dipotong di tengah, teks lengkap di tooltip, bisa diklik.
pub fn cell_text(
    ui: &mut Ui,
    text: &str,
    font: egui::FontId,
    color: Color32,
    width: f32,
) -> egui::Response {
    let shown = fit_middle(ui, text, &font, width - 2.0);
    let cut = shown != text;
    let resp = ui
        .add(egui::Label::new(RichText::new(shown).font(font).color(color)).sense(Sense::click()));
    if cut { resp.on_hover_text(text) } else { resp }
}

/// Teks sel yang bisa diklik: bergaris bawah dan berwarna utama saat disorot.
pub fn link_text(
    ui: &mut Ui,
    text: &str,
    font: egui::FontId,
    color: Color32,
    width: f32,
) -> egui::Response {
    let shown = fit_middle(ui, text, &font, width - 2.0);
    let id = ui.next_auto_id();
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let mut rt = RichText::new(shown).font(font);
    rt = if hovered {
        rt.color(PRIMARY).underline()
    } else {
        rt.color(color)
    };
    ui.add(egui::Label::new(rt).sense(Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Judul kolom tabel.
pub fn column_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(semibold(12.0)).color(MUTED));
}

/// Latar baris: kuning muda bila menuju Recycle Bin, abu tipis saat disorot.
/// Mengembalikan true bila kursor ada di baris.
pub fn row_background(ui: &mut Ui, checked: bool) -> bool {
    let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), ROW_H));
    let hovered = ui.rect_contains_pointer(rect);
    let fill = match (checked, hovered) {
        (true, true) => ROW_BIN_HOVER,
        (true, false) => ROW_BIN,
        (false, true) => ROW_HOVER,
        (false, false) => Color32::TRANSPARENT,
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(3), fill);
    }
    hovered
}

/// Status baris: kotak warna kecil + kata.
pub fn status_cell(ui: &mut Ui, text: &str, swatch: Color32, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(2), swatch);
    ui.add_space(2.0);
    ui.label(RichText::new(text).font(semibold(12.5)).color(color));
}

/// Tombol ikon di baris: samar, jelas saat baris disorot.
pub fn row_icon(ui: &mut Ui, glyph: &str, tip: &str, enabled: bool, strong: bool) -> bool {
    let color = if !enabled {
        HAIRLINE
    } else if strong {
        MUTED
    } else {
        Color32::from_rgb(168, 175, 170)
    };
    let btn = egui::Button::new(icon_text(glyph, 14.0, color))
        .frame(false)
        .min_size(Vec2::new(24.0, 24.0));
    ui.add_enabled(enabled, btn)
        .on_hover_text(tip)
        .on_disabled_hover_text(tip)
        .clicked()
}

/// Kotak teks dengan label di kiri dan tombol pilih folder.
pub fn path_input(ui: &mut Ui, label: &str, value: &mut String, hint: &str, width: f32) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [120.0, 30.0],
            egui::Label::new(RichText::new(label).color(MUTED)),
        );
        ui.add(
            egui::TextEdit::singleline(value)
                .desired_width(width)
                .hint_text(hint)
                .margin(egui::vec2(8.0, 6.0)),
        );
        if secondary(ui, Some(icon::FOLDER), "Pilih folder…", true).clicked()
            && let Some(dir) = rfd::FileDialog::new().pick_folder()
        {
            *value = diskpilot::util::path_to_string(&dir);
        }
    });
}

/// Pesan kosong yang mengajari cara memakai halaman. Rata kiri, tanpa ikon besar.
pub fn empty_state(ui: &mut Ui, _glyph: &str, title: &str, body_text: &str) {
    ui.add_space(18.0);
    ui.label(RichText::new(title).font(semibold(14.5)).color(TEXT));
    ui.add_space(2.0);
    ui.add(egui::Label::new(RichText::new(body_text).size(13.0).color(MUTED)).wrap());
    ui.add_space(18.0);
}

/// Pesan kosong dengan satu tombol aksi (mis. "Hapus saringan"). True bila ditekan.
pub fn empty_state_action(
    ui: &mut Ui,
    _glyph: &str,
    title: &str,
    body_text: &str,
    action: &str,
) -> bool {
    ui.add_space(18.0);
    ui.label(RichText::new(title).font(semibold(14.5)).color(TEXT));
    ui.add_space(2.0);
    ui.label(RichText::new(body_text).size(13.0).color(MUTED));
    ui.add_space(10.0);
    let clicked = secondary(ui, None, action, true).clicked();
    ui.add_space(18.0);
    clicked
}

/// Baris kerangka yang berdenyut selama pindai berjalan, sebagai ganti layar kosong.
pub fn skeleton(ui: &mut Ui, caption: &str) {
    let t = ui.input(|i| i.time) as f32;
    let pulse = 0.5 + 0.5 * (t * 3.0).sin();
    let shade = |base: Color32| {
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * pulse) as u8;
        Color32::from_rgb(
            mix(base.r(), GROUND.r()),
            mix(base.g(), GROUND.g()),
            mix(base.b(), GROUND.b()),
        )
    };
    let block = |ui: &mut Ui, w: f32, h: f32| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
        ui.painter()
            .rect_filled(r, CornerRadius::same(3), shade(HAIRLINE));
    };
    hairline(ui);
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 34.0;
        for w in [56.0, 74.0, 40.0, 70.0, 52.0] {
            ui.vertical(|ui| {
                block(ui, w, 18.0);
                ui.add_space(4.0);
                block(ui, w + 16.0, 9.0);
            });
        }
    });
    ui.add_space(14.0);
    ui.label(RichText::new(caption).size(12.5).color(MUTED));
    ui.add_space(10.0);
    hairline(ui);
    ui.add_space(10.0);
    // Lebar path bervariasi tapi tetap (bukan acak) supaya tidak berkedip.
    let widths = [0.62, 0.48, 0.71, 0.55, 0.66, 0.42, 0.58, 0.69];
    for (i, f) in widths.iter().enumerate() {
        if i == 3 {
            ui.add_space(10.0);
            block(ui, 150.0, 14.0);
            ui.add_space(8.0);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            block(ui, 14.0, 14.0);
            block(ui, 68.0, 16.0);
            let avail = ui.available_width();
            block(ui, (avail - 200.0).max(80.0) * f, 12.0);
        });
        ui.add_space(9.0);
    }
}

/// Jenis toast menentukan warna aksen di kiri.
#[derive(Clone, Copy, PartialEq)]
pub enum ToastKind {
    Done,
    Bin,
    Error,
}

/// Toast di pojok kanan bawah. Mengembalikan (tutup, aksi_ditekan, disorot).
pub fn toast(
    ctx: &egui::Context,
    anchor: egui::Pos2,
    kind: ToastKind,
    title: &str,
    detail: &str,
    action: Option<&str>,
    age: f32,
) -> (bool, bool, bool) {
    let mut close = false;
    let mut hovered = false;
    let mut act = false;
    // Muncul dengan geser naik singkat.
    let rise = (1.0 - (age / 0.18).min(1.0)) * 12.0;
    let (accent, glyph) = match kind {
        ToastKind::Done => (KEEP, icon::CHECK),
        ToastKind::Bin => (BIN, icon::DELETE),
        ToastKind::Error => (DANGER, icon::WARNING),
    };
    egui::Area::new(egui::Id::new("toast"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_BOTTOM)
        .fixed_pos(anchor + Vec2::new(0.0, rise))
        .show(ctx, |ui| {
            let resp = egui::Frame::new()
                .fill(SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .corner_radius(CornerRadius::same(6))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 4],
                    blur: 14,
                    spread: 0,
                    color: Color32::from_black_alpha(28),
                })
                .inner_margin(egui::Margin {
                    left: 14,
                    right: 10,
                    top: 10,
                    bottom: 10,
                })
                .show(ui, |ui| {
                    ui.set_width(360.0);
                    ui.horizontal(|ui| {
                        ui.label(icon_text(
                            glyph,
                            15.0,
                            if kind == ToastKind::Bin {
                                BIN_TEXT
                            } else {
                                accent
                            },
                        ));
                        ui.vertical(|ui| {
                            ui.set_width(286.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(title).font(semibold(13.5)).color(TEXT),
                                )
                                .wrap(),
                            );
                            if !detail.is_empty() {
                                ui.add(
                                    egui::Label::new(RichText::new(detail).size(12.5).color(MUTED))
                                        .wrap(),
                                );
                            }
                            if let Some(a) = action {
                                ui.add_space(6.0);
                                act = secondary(ui, None, a, true).clicked();
                            }
                        });
                        ui.with_layout(Layout::top_down(Align::Max), |ui| {
                            close = icon_button(ui, icon::CANCEL, "Tutup", true);
                        });
                    });
                });
            hovered = resp.response.contains_pointer();
        });
    (close, act, hovered)
}

/// Kotak pemberitahuan dengan ikon.
pub fn notice(ui: &mut Ui, glyph: &str, text: &str, bg: Color32, fg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(icon_text(glyph, 14.0, fg));
                ui.add(egui::Label::new(RichText::new(text).size(13.0).color(fg)).wrap());
            });
        });
}

/// Segmen pilihan (seperti tab kecil). Mengembalikan true bila nilai berubah.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(SUNKEN)
        .corner_radius(CornerRadius::same(7))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (opt, label) in options {
                    let selected = *value == *opt;
                    let text = RichText::new(*label).font(if selected {
                        semibold(13.5)
                    } else {
                        body(13.5)
                    });
                    let btn = egui::Button::new(text.color(if selected { TEXT } else { MUTED }))
                        .fill(if selected {
                            SURFACE
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if selected {
                            Stroke::new(1.0_f32, HAIRLINE)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(5))
                        .min_size(Vec2::new(0.0, 28.0));
                    if ui.add(btn).clicked() && !selected {
                        *value = *opt;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Tab hasil dengan garis bawah untuk yang aktif dan badge jumlah di kanan label.
pub fn result_tabs<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str, usize)]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 28.0;
        for (opt, label, count) in options {
            let selected = *value == *opt;
            let font = if selected { semibold(14.5) } else { body(14.5) };
            let label_g = ui.painter().layout_no_wrap(
                label.to_string(),
                font,
                if selected { TEXT } else { MUTED },
            );
            let (badge_bg, badge_fg) = if selected {
                (SUNKEN, TEXT)
            } else if *count == 0 {
                (SUNKEN, FAINT)
            } else {
                (SUNKEN, MUTED)
            };
            let badge_g = ui.painter().layout_no_wrap(
                diskpilot::util::format_count(*count),
                semibold(11.5),
                badge_fg,
            );
            let badge_w = (badge_g.size().x + 12.0).max(22.0);
            let size = Vec2::new(label_g.size().x + 7.0 + badge_w, 22.0);
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let p = ui.painter();
            p.galley(
                egui::pos2(rect.left(), rect.center().y - label_g.size().y / 2.0),
                label_g.clone(),
                TEXT,
            );
            let br = Rect::from_min_size(
                egui::pos2(rect.left() + label_g.size().x + 7.0, rect.center().y - 9.0),
                Vec2::new(badge_w, 18.0),
            );
            p.rect_filled(br, CornerRadius::same(4), badge_bg);
            p.galley(br.center() - badge_g.size() / 2.0, badge_g, badge_fg);
            if selected {
                let line = Rect::from_min_max(
                    egui::pos2(rect.left(), rect.bottom() + 6.0),
                    egui::pos2(rect.right(), rect.bottom() + 8.0),
                );
                p.rect_filled(line, CornerRadius::ZERO, RAIL);
            } else if resp.hovered() {
                let line = Rect::from_min_max(
                    egui::pos2(rect.left(), rect.bottom() + 7.0),
                    egui::pos2(rect.right(), rect.bottom() + 8.0),
                );
                p.rect_filled(line, CornerRadius::ZERO, BORDER);
            }
            if resp.clicked() {
                *value = *opt;
            }
        }
    });
    ui.add_space(8.0);
    hairline(ui);
}

/// Nomor halaman yang ditampilkan: selalu halaman pertama, terakhir, dan
/// dua di sekitar halaman aktif; celah diganti `None` (ditampilkan "…").
pub fn page_numbers(current: usize, pages: usize) -> Vec<Option<usize>> {
    if pages <= 7 {
        return (0..pages).map(Some).collect();
    }
    let lo = current.saturating_sub(1).max(1);
    let hi = (current + 1).min(pages - 2);
    let (lo, hi) = if current <= 2 {
        (1, 3)
    } else if current >= pages - 3 {
        (pages - 4, pages - 2)
    } else {
        (lo, hi)
    };
    let mut out = vec![Some(0)];
    if lo > 1 {
        out.push(None);
    }
    out.extend((lo..=hi).map(Some));
    if hi < pages - 2 {
        out.push(None);
    }
    out.push(Some(pages - 1));
    out
}

/// Pager bernomor: "‹ Sebelumnya  1 … 4 [5] 6 … 20  Berikutnya ›".
pub fn pager(ui: &mut Ui, page: &mut usize, pages: usize, total_label: &str) {
    if pages <= 1 {
        if !total_label.is_empty() {
            muted(ui, total_label);
        }
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let nav = |ui: &mut Ui, text: &str, enabled: bool| -> bool {
            let color = if enabled { TEXT } else { HAIRLINE };
            ui.add_enabled(
                enabled,
                egui::Button::new(RichText::new(text).size(13.0).color(color))
                    .frame(false)
                    .min_size(Vec2::new(0.0, 28.0)),
            )
            .clicked()
        };
        if nav(ui, "‹  Sebelumnya", *page > 0) {
            *page -= 1;
        }
        ui.add_space(6.0);
        for n in page_numbers(*page, pages) {
            match n {
                None => {
                    ui.add_sized(
                        [20.0, 28.0],
                        egui::Label::new(RichText::new("…").color(FAINT)),
                    );
                }
                Some(i) => {
                    let current = i == *page;
                    let btn = egui::Button::new(
                        RichText::new(format!("{}", i + 1))
                            .font(if current { semibold(13.0) } else { body(13.0) })
                            .color(if current { Color32::WHITE } else { TEXT }),
                    )
                    .fill(if current { RAIL } else { Color32::TRANSPARENT })
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(5))
                    .min_size(Vec2::new(30.0, 28.0));
                    if ui.add(btn).clicked() && !current {
                        *page = i;
                    }
                }
            }
        }
        ui.add_space(6.0);
        if nav(ui, "Berikutnya  ›", *page + 1 < pages) {
            *page += 1;
        }
        if !total_label.is_empty() {
            ui.add_space(12.0);
            muted(ui, total_label);
        }
    });
}

/// Bar kapasitas tipis.
pub fn meter(ui: &mut Ui, fraction: f32, width: f32, track: Color32, fill: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 5.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(3), track);
    let mut f = rect;
    f.set_width(rect.width() * fraction.clamp(0.0, 1.0));
    ui.painter().rect_filled(f, CornerRadius::same(3), fill);
}

/// Baris kanan-ke-kiri untuk tombol di ujung kanan.
pub fn right_aligned<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.with_layout(Layout::right_to_left(Align::Center), add)
        .inner
}

#[cfg(test)]
mod tests {
    use super::page_numbers;

    #[test]
    fn page_numbers_keep_ends_and_neighbours() {
        let show = |c, p| -> String {
            page_numbers(c, p)
                .into_iter()
                .map(|n| n.map(|i| (i + 1).to_string()).unwrap_or_else(|| "…".into()))
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(show(0, 5), "1 2 3 4 5");
        assert_eq!(show(0, 20), "1 2 3 4 … 20");
        assert_eq!(show(9, 20), "1 … 9 10 11 … 20");
        assert_eq!(show(19, 20), "1 … 17 18 19 20");
        assert_eq!(show(3, 20), "1 … 3 4 5 … 20");
    }
}
