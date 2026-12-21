//! Foto mirip: hash persepsi (dHash 64-bit) untuk gambar yang sama walau sudah
//! di-resize, dikompres ulang, atau diganti formatnya.
//!
//! Cara kerja dHash: gambar diperkecil jadi 9×8 abu-abu, lalu tiap bit menyatakan
//! apakah piksel lebih terang dari tetangga kanannya. Dua gambar yang tampak sama
//! menghasilkan bit yang hampir sama; jaraknya diukur dengan jumlah bit yang beda
//! (jarak Hamming, 0–64).
//!
//! dHash hanya melihat terang-gelap, jadi gambar dengan komposisi sama tapi warna
//! lain (misalnya wallpaper varian warna) bisa terlihat sama. Karena itu setiap
//! gambar juga punya sidik warna: rata-rata RGB dari 2×2 bagian gambar.

use image::{DynamicImage, ImageDecoder, ImageReader};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

/// Jarak Hamming maksimum agar dua gambar dianggap mirip.
/// Resize dan kompres ulang biasanya 0–4; foto berbeda biasanya di atas 15.
pub const MAX_DISTANCE: u32 = 6;

/// Selisih maksimum tiap kanal warna (skala 0–31) agar dua gambar dianggap sewarna.
const MAX_COLOR_STEP: u64 = 2;

/// File gambar yang lebih kecil dari ini dilewati (ikon, thumbnail cache, dsb.).
pub const MIN_IMAGE_BYTES: u64 = 16 * 1024;

const IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "jfif", "jpe", "png", "webp", "bmp", "gif", "tif", "tiff",
];

#[derive(Serialize, Clone, Debug)]
pub struct VisualFile {
    pub path: String,
    pub size: u64,
    pub modified: i64,
    pub width: u32,
    pub height: u32,
    /// Kemiripan dengan file pertama di grup, 0–100.
    pub similarity: u8,
}

#[derive(Serialize, Clone, Debug)]
pub struct VisualGroup {
    /// ID pendek, misalnya "F-0001".
    pub id: String,
    /// Urutan: resolusi terbesar dulu, lalu ukuran file terbesar.
    pub files: Vec<VisualFile>,
}

/// Hasil hash satu gambar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageHash {
    pub hash: u64,
    /// Sidik warna: 12 nilai 5-bit (2×2 bagian × RGB).
    pub color: u64,
    pub width: u32,
    pub height: u32,
}

/// Sidik visual lengkap satu gambar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signature {
    pub hash: u64,
    pub color: u64,
}

impl Signature {
    /// Tampak sama: pola terang-gelap dekat dan warnanya sama.
    pub fn matches(&self, other: &Signature) -> bool {
        distance(self.hash, other.hash) <= MAX_DISTANCE && color_close(self.color, other.color)
    }
}

pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
        .unwrap_or(false)
}

/// Buka gambar, terapkan orientasi EXIF. Mengembalikan gambar dan ukuran aslinya.
fn decode(path: &Path) -> Option<(DynamicImage, u32, u32)> {
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let (w, h) = (img.width(), img.height());
    Some((img, w, h))
}

/// dHash dari gambar yang sudah dibuka. None untuk gambar polos (satu warna),
/// karena semua gambar polos akan terlihat "mirip" satu sama lain.
pub fn dhash(img: &DynamicImage) -> Option<u64> {
    let small = img
        .thumbnail(64, 64)
        .resize_exact(9, 8, image::imageops::FilterType::Triangle)
        .to_luma8();
    let px = small.as_raw();
    let (min, max) = px
        .iter()
        .fold((255u8, 0u8), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    if max.saturating_sub(min) < 8 {
        return None;
    }
    let mut hash = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            let left = px[y * 9 + x];
            let right = px[y * 9 + x + 1];
            hash = (hash << 1) | u64::from(left > right);
        }
    }
    Some(hash)
}

/// Rata-rata RGB dari 2×2 bagian gambar, masing-masing 5 bit.
pub fn color_signature(img: &DynamicImage) -> u64 {
    let small = img
        .thumbnail(64, 64)
        .resize_exact(2, 2, image::imageops::FilterType::Triangle)
        .to_rgb8();
    let mut sig = 0u64;
    for v in small.as_raw() {
        sig = (sig << 5) | u64::from(v >> 3);
    }
    sig
}

pub fn color_close(a: u64, b: u64) -> bool {
    (0..12).all(|i| {
        let x = (a >> (i * 5)) & 31;
        let y = (b >> (i * 5)) & 31;
        x.abs_diff(y) <= MAX_COLOR_STEP
    })
}

/// Hash persepsi satu file gambar. None bila tidak bisa dibaca atau polos.
pub fn hash_image(path: &Path) -> Option<ImageHash> {
    let (img, width, height) = decode(path)?;
    let hash = dhash(&img)?;
    Some(ImageHash {
        hash,
        color: color_signature(&img),
        width,
        height,
    })
}

/// Thumbnail RGBA untuk pratinjau di GUI, sisi terpanjang `max` piksel.
pub fn thumbnail_rgba(path: &Path, max: u32) -> Option<(u32, u32, Vec<u8>)> {
    let (img, _, _) = decode(path)?;
    let t = img.thumbnail(max, max).to_rgba8();
    Some((t.width(), t.height(), t.into_raw()))
}

pub fn distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

pub fn similarity(a: u64, b: u64) -> u8 {
    (100 - distance(a, b) * 100 / 64) as u8
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }
    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.parent[ra.max(rb)] = ra.min(rb);
        }
    }
}

/// Kumpulkan gambar yang saling cocok (langsung atau berantai). Mengembalikan
/// indeks ke `sigs`, hanya kelompok berisi ≥ 2 anggota. Pakai `split_by_anchor`
/// sesudahnya agar rantai A~B~C tidak menyatukan A dan C.
///
/// Agar tidak membandingkan semua pasangan (n²), hash dipecah jadi 7 potongan.
/// Dua hash berjarak ≤ 6 pasti punya minimal satu potongan yang sama persis,
/// jadi cukup membandingkan hash yang berbagi potongan.
pub fn group_hashes(sigs: &[Signature]) -> Vec<Vec<usize>> {
    const CHUNKS: [(u32, u32); 7] = [(0, 9), (9, 9), (18, 9), (27, 9), (36, 9), (45, 9), (54, 10)];
    let mut uf = UnionFind::new(sigs.len());
    for (shift, bits) in CHUNKS {
        let mask = (1u64 << bits) - 1;
        let mut buckets: HashMap<u64, Vec<usize>> = HashMap::new();
        for (i, s) in sigs.iter().enumerate() {
            buckets.entry((s.hash >> shift) & mask).or_default().push(i);
        }
        for members in buckets.values() {
            for (a, &i) in members.iter().enumerate() {
                for &j in &members[a + 1..] {
                    if sigs[i].matches(&sigs[j]) {
                        uf.union(i, j);
                    }
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..sigs.len() {
        let r = uf.find(i);
        groups.entry(r).or_default().push(i);
    }
    let mut out: Vec<Vec<usize>> = groups.into_values().filter(|g| g.len() >= 2).collect();
    out.sort();
    out
}

/// Pecah satu kelompok menjadi grup yang setiap anggotanya cocok langsung dengan
/// anggota pertamanya. `members` sudah diurutkan: yang paling layak disimpan dulu.
pub fn split_by_anchor(members: &[usize], sigs: &[Signature]) -> Vec<Vec<usize>> {
    let mut rest: Vec<usize> = members.to_vec();
    let mut out = Vec::new();
    while let Some(&anchor) = rest.first() {
        let (group, others): (Vec<usize>, Vec<usize>) = rest
            .iter()
            .partition(|&&m| m == anchor || sigs[anchor].matches(&sigs[m]));
        if group.len() >= 2 {
            out.push(group);
        }
        rest = others;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    /// Gambar uji dengan pola gradasi dan kotak, cukup "bertekstur" untuk dHash.
    fn sample(w: u32, h: u32) -> DynamicImage {
        let mut img = RgbImage::new(w, h);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let block = if (fx * 4.0) as u32 % 2 == (fy * 3.0) as u32 % 2 {
                90
            } else {
                0
            };
            let v = (fx * 120.0 + fy * 40.0) as u8 + block;
            *p = Rgb([v, v / 2, 255 - v]);
        }
        DynamicImage::ImageRgb8(img)
    }

    fn sig_of(path: &Path) -> (ImageHash, Signature) {
        let h = hash_image(path).unwrap();
        (
            h,
            Signature {
                hash: h.hash,
                color: h.color,
            },
        )
    }

    #[test]
    fn resized_and_recompressed_images_match() {
        let dir = std::env::temp_dir().join(format!("diskpilot_visual_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let original = sample(1200, 900);
        original.save(dir.join("asli.png")).unwrap();
        original
            .resize(400, 300, image::imageops::FilterType::Lanczos3)
            .to_rgb8()
            .save_with_format(dir.join("kecil.jpg"), image::ImageFormat::Jpeg)
            .unwrap();
        original.fliph().save(dir.join("lain.png")).unwrap();
        // Komposisi sama, warna berbeda (seperti wallpaper varian warna).
        let mut tinted = original.to_rgb8();
        for p in tinted.pixels_mut() {
            p.0 = [p.0[2], p.0[0], p.0[1]];
        }
        tinted.save(dir.join("warna lain.png")).unwrap();

        let (a, sa) = sig_of(&dir.join("asli.png"));
        let (b, sb) = sig_of(&dir.join("kecil.jpg"));
        let (_, sc) = sig_of(&dir.join("lain.png"));
        let (_, sd) = sig_of(&dir.join("warna lain.png"));
        assert_eq!((a.width, a.height), (1200, 900));
        assert_eq!((b.width, b.height), (400, 300));
        assert!(sa.matches(&sb), "resize: {}", distance(a.hash, b.hash));
        assert!(!sa.matches(&sc), "gambar dibalik dianggap sama");
        assert!(!sa.matches(&sd), "warna lain dianggap sama");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flat_images_are_skipped() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(50, 50, Rgb([200, 10, 10])));
        assert!(dhash(&img).is_none());
    }

    #[test]
    fn groups_near_hashes_only() {
        let a = 0xF0F0_1234_ABCD_0F0Fu64;
        let s = |hash| Signature { hash, color: 0 };
        let sigs = [
            s(a),
            s(a ^ 0b101),
            s(a ^ 0xFFFF_FFFF),
            s(a ^ (1 << 63)),
            s(0x0123_4567_89AB_CDEF),
            Signature { hash: a, color: 31 },
        ];
        assert_eq!(group_hashes(&sigs), vec![vec![0, 1, 3]]);
    }

    #[test]
    fn anchor_split_breaks_chains() {
        // 0~1 dan 1~2, tetapi 0 dan 2 berjarak 8: jangan satu grup.
        let s = |hash| Signature { hash, color: 0 };
        let sigs = [s(0), s(0xF), s(0xFF)];
        assert_eq!(group_hashes(&sigs), vec![vec![0, 1, 2]]);
        assert_eq!(split_by_anchor(&[0, 1, 2], &sigs), vec![vec![0, 1]]);
        assert_eq!(split_by_anchor(&[1, 0, 2], &sigs), vec![vec![1, 0, 2]]);
    }
}
