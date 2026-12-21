<p align="center"><img src="docs/banner.png" alt="diskpilot: pemeriksa disk portable untuk Windows"></p>

# diskpilot

Pemeriksa disk portable untuk Windows, ditulis dengan Rust. Cari file duplikat, file yang sama beda versi, dan file terbesar di seluruh disk, lalu pilih sendiri mana yang dikirim ke Recycle Bin. Tidak perlu instalasi, tidak ada koneksi internet.

![Hasil pindai: tabel duplikat dengan status, nama, folder, ukuran, dan tanggal](docs/screenshot-pindai.png)

## Cara pasang

diskpilot tidak perlu di-install. Cukup unduh, ekstrak, lalu jalankan.

1. Buka halaman [Releases](https://github.com/giwdev/diskpilot/releases/latest) dan unduh `diskpilot-portable-vX.Y.Z.zip`.
2. Klik kanan zip → **Extract All…**, lalu pilih folder tujuan, misalnya `D:\Aplikasi\diskpilot` atau flashdisk.
3. Buka folder hasil ekstrak, lalu klik dua kali `diskpilot.exe`.
4. Jika muncul layar biru **"Windows protected your PC"** (SmartScreen), klik **More info → Run anyway**. Peringatan ini muncul karena exe belum ditandatangani dengan sertifikat berbayar, bukan karena berbahaya. Cara memastikan file tidak berubah ada di poin berikutnya.
5. (Opsional) Cek keaslian zip. Buka PowerShell di folder unduhan, jalankan perintah di bawah, lalu cocokkan hasilnya dengan isi file `.sha256` di halaman rilis:

   ```powershell
   (Get-FileHash .\diskpilot-portable-vX.Y.Z.zip -Algorithm SHA256).Hash
   ```

6. (Opsional) Buat shortcut: klik kanan `diskpilot.exe` → **Show more options → Send to → Desktop (create shortcut)**.

**Kebutuhan:** Windows 10 atau 11 64-bit. Tidak perlu Visual C++ Redistributable, .NET, atau koneksi internet.

**Memperbarui:** timpa `diskpilot.exe` dan `diskpilot-cli.exe` dengan versi baru. Folder `data\` (indeks dan catatan) boleh dibiarkan.

**Menghapus:** hapus foldernya. diskpilot tidak menulis ke Registry dan tidak memasang apa pun. Jika folder aplikasi tidak bisa ditulis (misalnya di `Program Files`), data disimpan di `%LOCALAPPDATA%\diskpilot`; hapus juga folder itu.

### Build dari kode sumber

1. Pasang [Rust](https://rustup.rs) (toolchain `stable-x86_64-pc-windows-msvc`) dan [Build Tools for Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/) dengan workload **Desktop development with C++**.
2. Unduh kode lalu build:

   ```powershell
   git clone https://github.com/giwdev/diskpilot.git
   cd diskpilot
   cargo build --release
   ```

3. Hasilnya `target\release\diskpilot.exe` (GUI) dan `target\release\diskpilot-cli.exe` (baris perintah).

## Kegunaan

`diskpilot` membantu mengetahui apakah ada file atau aplikasi yang sama atau serupa di seluruh disk, file apa yang paling memakan ruang, lalu membersihkan file sementara dan merapikan folder. Semua aksi bersifat laporan sampai pengguna memberi persetujuan, dan file yang dihapus selalu masuk Recycle Bin.

## Fitur

1. **Pindai (`scan`)** — seluruh disk (satu atau beberapa drive sekaligus) atau satu folder. Hasilnya:
   - **Duplikat persis** (hash BLAKE3), dengan ID grup stabil `G-0001`.
   - **Serupa beda versi** (`S-0001`), dari nama file yang dinormalkan (angka versi, `Setup`, `(1)`, `- Copy`, `x64`, dll. dibuang) dan metadata produk `.exe`/`.dll`. Nama kamera generik (`IMG_`, `VID_`, `DSC_`, `PXL_`, `Screenshot`, `WA`…) tidak lagi dikelompokkan.
   - **Foto mirip** (`F-0001`, opsional: centang "Cari foto mirip" atau `--photos`) — foto yang sama walau sudah di-resize, dikompres ulang (misalnya lewat WhatsApp), atau diganti formatnya. Dibandingkan dengan hash persepsi (dHash) ditambah sidik warna, jadi tidak tergantung nama file. Tiap grup menampilkan pratinjau gambar; foto beresolusi terbesar ada di depan, dan "Sisakan resolusi terbesar" mencentang sisanya.
   - **File terbesar** (bawaan 500 di GUI, `--largest N` di CLI).
   Di GUI, arahkan kursor ke nama file gambar untuk melihat pratinjaunya (di semua tab), klik dua kali nama untuk membuka file, dan klik kolom Folder untuk membuka Explorer dengan file itu langsung terpilih. Setiap file juga bisa dibuka, dibuka lokasinya di Explorer, disalin path-nya, atau dikirim satu per satu ke Recycle Bin. Ada pemilihan otomatis "sisakan yang terlama / terbaru / path terpendek / path terpanjang", filter, urutan, halaman, dan ekspor CSV.
2. **Bandingkan (`compare`)** — cari file sama atau serupa di dua lokasi. Lokasi yang sama atau bersarang ditolak. Mode `--fast` mencocokkan ukuran + 64 KB awal, tengah, akhir file.
3. **Aplikasi (`apps`)** — aplikasi terpasang dari Registry, dikelompokkan yang sama atau serupa beda versi.
4. **Bersihkan (`clean`)** — pratinjau temp dan cache (temp pengguna/Windows, cache Chrome/Edge/Firefox, crash dump, thumbnail, Windows Update, WER), lalu kirim ke Recycle Bin.
5. **Rapikan (`tidy`)** — pindahkan file di tingkat atas folder ke subfolder per jenis. Bisa dibatalkan dengan `undo`.
6. **Indeks** — hash, sidik foto, dan metadata produk disimpan di SQLite (`data/index.sqlite3`) agar pindai ulang lebih cepat.
7. **Progres dan batal** — bilah status menampilkan tahap, jumlah file, ukuran, dan path yang sedang dibaca; pindai bisa dibatalkan kapan saja. Selama pindai, area hasil menampilkan baris kerangka yang berdenyut.
8. **Pemberitahuan (toast)** — di pojok kanan bawah setelah pindai, pembandingan, atau pengiriman ke Recycle Bin selesai, dengan tombol "Buka Recycle Bin". Hilang sendiri setelah 8 detik, tertahan selama disorot.
9. **Tabel hasil** — kolom Status, Nama, Folder, Ukuran, Diubah; nama file dan folder dipisah dan dipotong di tengah bila panjang; baris yang dicentang berlatar kuning muda. Jumlah per tab tampil sebagai badge; halaman bernomor (`‹ Sebelumnya 1 … 4 5 6 … 20 Berikutnya ›`); saringan tanpa hasil menampilkan tombol "Hapus saringan".

## Prinsip keamanan

- Mode bawaan hanya laporan. Tidak ada file dihapus atau dipindahkan tanpa konfirmasi di GUI atau opsi `--apply` di CLI.
- File yang dihapus selalu dikirim ke **Recycle Bin**, tidak ada hapus permanen.
- **Salinan terakhir tidak pernah dihapus**: minimal satu salinan yang masih ada di setiap grup duplikat disisakan, dan sebelum salinan lain dipindahkan ukurannya dicek dan isinya di-hash ulang terhadap salinan yang disisakan. File yang berubah sejak pindai ditolak.
- **Folder sistem** (`Windows`, `Program Files`, `Program Files (x86)`, `ProgramData`, `$Recycle.Bin`, `System Volume Information`, `Windows.old`, `Recovery`, dll.) dilewati secara bawaan. Bisa ikut dipindai (`--include-system` / centang di GUI), tetapi file di sana, akar drive, serta `pagefile.sys`/`hiberfil.sys`/`swapfile.sys` tidak bisa dihapus dari aplikasi.
- File cloud yang belum diunduh (OneDrive "Files On-Demand") tidak dibaca, supaya tidak memicu unduhan.
- Symlink dan junction tidak diikuti. Hardlink tidak dihitung sebagai duplikat (dicek dengan ID file).
- File program (`.exe`, `.bat`, `.ps1`, dll.) tidak dijalankan dari daftar hasil; yang tersedia hanya "Buka lokasi".
- Setiap pemindahan ke Recycle Bin dicatat di `data\logs\trash-*.json`.
- Tidak ada koneksi jaringan. Runtime C statis (`+crt-static`).

## Cara pakai

### GUI

Klik dua kali `diskpilot.exe`. Seret folder ke `diskpilot.exe`, atau jalankan `diskpilot.exe "D:\Folder"`, untuk langsung memindai folder itu.

- **Pindai** — pilih "Seluruh disk" (centang drive) atau "Satu folder", atur ukuran minimum, tekan "Mulai pindai". Di hasil, centang salinan secara manual atau pakai "Pilih otomatis", lalu "Kirim ke Recycle Bin" di baki bawah. Aplikasi menolak jika semua salinan dalam satu grup dicentang.
- **Bandingkan** — isi dua drive/folder, tekan "Bandingkan".
- **Aplikasi** — tekan "Muat aplikasi terpasang".
- **Bersihkan** — atur umur file, pindai temp dan cache, pilih kategori, kirim ke Recycle Bin.
- **Rapikan** — pilih folder, lihat rencana, pindahkan. "Undo perapian terakhir" membatalkan.

### CLI

```text
diskpilot-cli.exe scan D:\ E:\Foto
diskpilot-cli.exe scan --all-drives --min-size 1048576 --largest 200
diskpilot-cli.exe scan C:\ --include-system
diskpilot-cli.exe scan "%USERPROFILE%\Pictures" --photos
diskpilot-cli.exe compare E:\ G:\ --fast --min-size 1048576
diskpilot-cli.exe apps
diskpilot-cli.exe clean
diskpilot-cli.exe clean --apply --only chrome,edge
diskpilot-cli.exe tidy "%USERPROFILE%\Downloads"
diskpilot-cli.exe tidy "%USERPROFILE%\Downloads" --apply
diskpilot-cli.exe undo
```

Tambahkan `--json` untuk keluaran JSON. Temp Windows dan cache Windows Update butuh hak admin.

## Struktur proyek

| Path | Isi |
|---|---|
| `src/main.rs` | Aplikasi GUI (eframe/egui 0.31) |
| `src/ui/theme.rs`, `src/ui/widgets.rs` | Warna, font Segoe/Consolas/Segoe Icons, dan komponen tampilan |
| `src/bin/diskpilot-cli.rs` | Aplikasi CLI (clap) |
| `src/scan.rs` | Penelusuran banyak drive, progres/batal, hash, duplikat, file terbesar, compare |
| `src/ops.rs` | Kirim ke Recycle Bin dengan pengaman salinan terakhir dan verifikasi hash |
| `src/similar.rs` | Normalisasi nama dan pengelompokan file/aplikasi serupa |
| `src/visual.rs` | Foto mirip: dHash, sidik warna, pengelompokan, thumbnail |
| `src/pe.rs` | Metadata versi `.exe`/`.dll` |
| `src/apps.rs` | Aplikasi terpasang dari Registry |
| `src/clean.rs` | Pemindai dan pembersih temp/cache |
| `src/tidy.rs` | Rencana perapian, eksekusi, undo |
| `src/index.rs` | Indeks SQLite |
| `src/logs.rs` | Catatan undo dan hapus di folder data |
| `src/report.rs` | Laporan teks CLI |
| `src/util.rs` | Format, path, daftar drive, folder terlindungi, folder data portable |
| `icon/` | Ikon aplikasi: sumber PNG, `diskpilot.ico` (16–256 px, ditanam ke exe), `diskpilot-256.png` (ikon jendela) |
| `build.rs` | Menanam ikon dan info versi ke exe (crate `winresource`) |
| `PRODUCT.md`, `DESIGN.md` | Tujuan produk dan sistem tampilan |
| `packaging/README.txt` | Petunjuk singkat yang ikut di dalam zip rilis |
| `.github/workflows/` | CI (tes, clippy, fmt) dan rilis otomatis saat tag `v*` di-push |
| `docs/` | Tangkapan layar untuk README |

## Build dan tes

Butuh Rust 1.99 (`x86_64-pc-windows-msvc`) dan build tools MSVC.

```text
cargo test
cargo build --release
```

## Dependensi utama

`eframe` 0.31 (egui), `image` 0.25 (JPEG, PNG, WebP, BMP, GIF, TIFF), `rfd` 0.18, `blake3`, `rayon`, `walkdir`, `file-id`, `rusqlite` 0.44 (SQLite bundled), `trash` 5.4, `windows` 0.101 (metadata versi, daftar drive), `winreg` 0.56, `clap` 4.6, `serde`/`serde_json`.

## Pengujian

`cargo test` menjalankan 22 tes, antara lain: akar path yang tepat (`D:\Data` bukan akar `D:\Data2`), folder sistem terlindungi, pindai lintas drive dan file terbesar, pindai bisa dibatalkan, menolak menghapus salinan terakhir, menolak salinan yang isinya berubah sejak dipindai, nama kamera tidak dikelompokkan, foto yang di-resize dan dikompres ulang tetap cocok sementara gambar dibalik atau beda warna tidak, rantai kemiripan tidak menyatukan foto yang berbeda, pesan gagal Windows diterjemahkan, dan nomor halaman. GitHub Actions menjalankan `cargo fmt --check`, `cargo clippy -D warnings`, tes, dan build release di Windows untuk setiap push dan pull request.

Tampilan GUI diuji secara manual. Laporan bug dan tangkapan layar lewat Issues sangat membantu.

## Batasan yang diketahui

- Mode cepat (`--fast`) memakai sidik 64 KB awal, tengah, akhir dan ukuran, bukan hash penuh. Mode cepat tidak memakai atau menulis indeks.
- Ruang disk baru benar-benar lega setelah Recycle Bin dikosongkan (sesuai pilihan "Recycle Bin saja").
- File yang dikunci proses lain gagal dipindahkan; rinciannya tampil di panel kegagalan.
- Foto mirip hanya menemukan foto yang **tampak sama**: crop besar, rotasi, filter atau perubahan warna tidak terdeteksi, dan foto beruntun (burst) yang sangat mirip bisa ikut terkelompok, jadi tetap periksa pratinjaunya. Format HEIC/RAW belum didukung. Pindai pertama dengan foto mirip lebih lama karena setiap gambar ≥ 16 KB dibuka; pindai berikutnya memakai indeks.
- Hasil pindai tidak disimpan antar sesi GUI; tutup aplikasi berarti pindai ulang (indeks membuat pindai ulang lebih cepat).

## Membuat rilis

```text
# naikkan version di Cargo.toml, catat di CHANGELOG.md, lalu:
git tag v0.2.1
git push origin v0.2.1
```

Workflow `release.yml` membangun exe, membuat `diskpilot-portable-v0.2.1.zip` beserta `.sha256`, dan melampirkannya ke GitHub Releases.

## Lisensi

Copyright 2026 giwdev. Dilisensikan di bawah [Apache License 2.0](LICENSE).

Anda boleh memakai, mengubah, dan membagikan ulang diskpilot, termasuk untuk keperluan komersial. Jika membagikan ulang kode atau aplikasinya, sertakan file [LICENSE](LICENSE), pertahankan keterangan di [NOTICE](NOTICE) (nama pembuat dan tautan ke repo ini), dan beri keterangan pada file yang Anda ubah.

Versi 0.2.0 dirilis dengan lisensi MIT.
