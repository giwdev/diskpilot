//! Warna, huruf, dan gaya dasar diskpilot.
//!
//! Dunia visual: papan petunjuk di depot daur ulang. Rel hijau tua untuk navigasi,
//! lantai terang untuk kerja, dan satu warna per "jalur": hijau = disimpan,
//! kuning = menuju Recycle Bin. Kuning tidak dipakai untuk hal lain.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke,
    TextStyle,
};
use std::sync::Arc;

// Rel navigasi
pub const RAIL: Color32 = Color32::from_rgb(15, 61, 46);
pub const RAIL_TEXT: Color32 = Color32::from_rgb(207, 224, 214);
pub const RAIL_MUTED: Color32 = Color32::from_rgb(150, 184, 166);
pub const RAIL_ACTIVE: Color32 = Color32::from_rgb(31, 122, 77);
pub const RAIL_HOVER: Color32 = Color32::from_rgb(24, 82, 62);
pub const RAIL_TRACK: Color32 = Color32::from_rgb(36, 90, 70);
/// Drive hampir penuh, di atas rel gelap (bukan kuning: kuning khusus Recycle Bin).
pub const RAIL_WARN: Color32 = Color32::from_rgb(242, 139, 122);

// Permukaan kerja
pub const GROUND: Color32 = Color32::from_rgb(244, 245, 241);
pub const SURFACE: Color32 = Color32::from_rgb(255, 255, 255);
pub const SUNKEN: Color32 = Color32::from_rgb(233, 236, 231);
pub const HAIRLINE: Color32 = Color32::from_rgb(215, 220, 214);
pub const BORDER: Color32 = Color32::from_rgb(190, 198, 190);
pub const TEXT: Color32 = Color32::from_rgb(27, 31, 29);
pub const MUTED: Color32 = Color32::from_rgb(84, 92, 88);
pub const FAINT: Color32 = Color32::from_rgb(120, 128, 123);

// Aksi utama (bukan hapus)
pub const PRIMARY: Color32 = RAIL;
pub const PRIMARY_HOVER: Color32 = Color32::from_rgb(22, 84, 63);

// Jalur: disimpan
pub const KEEP: Color32 = Color32::from_rgb(31, 122, 77);
pub const KEEP_TEXT: Color32 = Color32::from_rgb(25, 89, 57);

// Jalur: menuju Recycle Bin (warna ini hanya untuk itu)
pub const BIN: Color32 = Color32::from_rgb(224, 161, 0);
pub const BIN_HOVER: Color32 = Color32::from_rgb(240, 178, 20);
pub const BIN_TEXT: Color32 = Color32::from_rgb(110, 78, 0);
pub const BIN_INK: Color32 = Color32::from_rgb(33, 26, 6);

// Status
pub const DANGER: Color32 = Color32::from_rgb(180, 35, 24);
pub const DANGER_BG: Color32 = Color32::from_rgb(253, 232, 230);
pub const INFO_BG: Color32 = Color32::from_rgb(228, 238, 233);
pub const LOCKED_TEXT: Color32 = Color32::from_rgb(78, 84, 96);

// Baris tabel
pub const ROW_HOVER: Color32 = Color32::from_rgb(236, 239, 233);
pub const ROW_BIN: Color32 = Color32::from_rgb(252, 244, 216);
pub const ROW_BIN_HOVER: Color32 = Color32::from_rgb(249, 237, 196);

pub const SEMIBOLD: &str = "semibold";
pub const ICONS: &str = "icons";

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

fn load_font(name: &str) -> Option<Vec<u8>> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    std::fs::read(std::path::Path::new(&windir).join("Fonts").join(name)).ok()
}

/// Pakai huruf sistem Windows (Segoe UI, Consolas, Segoe Fluent Icons) bila ada.
/// Jika tidak ada, huruf bawaan egui tetap dipakai sehingga aplikasi tetap jalan.
pub fn install_fonts(ctx: &egui::Context) -> bool {
    let mut fonts = FontDefinitions::default();
    let mut have_icons = false;

    if let Some(data) = load_font("segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe".into(), Arc::new(FontData::from_owned(data)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".into());
    }
    let semibold_key = if let Some(data) = load_font("seguisb.ttf") {
        fonts.font_data.insert(
            "segoe-semibold".into(),
            Arc::new(FontData::from_owned(data)),
        );
        "segoe-semibold"
    } else if fonts.font_data.contains_key("segoe") {
        "segoe"
    } else {
        "Ubuntu-Light"
    };
    let mut semibold_chain = vec![semibold_key.to_string()];
    semibold_chain.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), semibold_chain);

    if let Some(data) = load_font("consola.ttf") {
        fonts
            .font_data
            .insert("consolas".into(), Arc::new(FontData::from_owned(data)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "consolas".into());
    }

    let icon_data = load_font("SegoeIcons.ttf").or_else(|| load_font("segmdl2.ttf"));
    let mut icon_chain = Vec::new();
    if let Some(data) = icon_data {
        fonts
            .font_data
            .insert("icons".into(), Arc::new(FontData::from_owned(data)));
        icon_chain.push("icons".to_string());
        have_icons = true;
    }
    icon_chain.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts
        .families
        .insert(FontFamily::Name(ICONS.into()), icon_chain);

    ctx.set_fonts(fonts);
    have_icons
}

pub fn apply_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::light();
    v.panel_fill = GROUND;
    v.window_fill = SURFACE;
    v.window_stroke = Stroke::new(1.0_f32, HAIRLINE);
    v.window_corner_radius = CornerRadius::same(8);
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(48),
    };
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(36),
    };
    v.extreme_bg_color = SURFACE;
    v.faint_bg_color = SUNKEN;
    v.code_bg_color = SUNKEN;
    v.override_text_color = None;
    v.hyperlink_color = KEEP;
    v.selection.bg_fill = Color32::from_rgb(196, 226, 208);
    v.selection.stroke = Stroke::new(1.0_f32, KEEP_TEXT);
    v.text_cursor.stroke = Stroke::new(2.0_f32, RAIL);

    let radius = CornerRadius::same(6);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = SURFACE;
    w.noninteractive.weak_bg_fill = SURFACE;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.noninteractive.corner_radius = radius;

    w.inactive.bg_fill = SURFACE;
    w.inactive.weak_bg_fill = SURFACE;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.inactive.corner_radius = radius;
    w.inactive.expansion = 0.0;

    w.hovered.bg_fill = SUNKEN;
    w.hovered.weak_bg_fill = SUNKEN;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, FAINT);
    w.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.hovered.corner_radius = radius;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = HAIRLINE;
    w.active.weak_bg_fill = HAIRLINE;
    w.active.bg_stroke = Stroke::new(1.0_f32, RAIL);
    w.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.active.corner_radius = radius;
    w.active.expansion = 0.0;

    w.open = w.active;

    ctx.set_visuals(v);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Small, body(12.0)),
        (TextStyle::Body, body(14.0)),
        (TextStyle::Button, body(14.0)),
        (TextStyle::Heading, semibold(22.0)),
        (TextStyle::Monospace, mono(13.0)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size = egui::vec2(32.0, 30.0);
    style.spacing.icon_width = 16.0;
    style.spacing.icon_width_inner = 9.0;
    style.spacing.combo_width = 140.0;
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.spacing.window_margin = Margin::same(20);
    style.spacing.menu_margin = Margin::same(6);
    style.interaction.tooltip_delay = 0.35;
    ctx.set_style(style);
}
