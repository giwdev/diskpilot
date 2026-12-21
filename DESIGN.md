# DESIGN.md — diskpilot

Sistem tampilan aplikasi GUI (egui, Windows). Sumber kebenaran ada di kode: `src/ui/theme.rs` (warna, font, gaya) dan `src/ui/widgets.rs` (komponen). Dokumen ini menjelaskan aturannya.

## Arah: depot daur ulang

Seperti papan di atas bak-bak depot daur ulang: setiap barang punya bak, setiap bak punya label tegas, dan hanya satu warna yang berarti "ini dibuang". Pengguna adalah petugas yang memilah, bukan penonton.

- **Tesis:** pemilahan yang jelas, bukan dekorasi. Status dibaca dari teks label dan warna, tidak pernah dari warna saja.
- **Kuning hanya untuk Recycle Bin.** `BIN` (#E0A100) dipakai untuk status "Ke Recycle Bin", latar baris yang dicentang (`ROW_BIN`), baki pilihan, dan tombol "Kirim ke Recycle Bin". Tidak untuk peringatan umum, sorotan, atau grafik lain.
- **Hijau = simpan / aplikasi.** Rel kiri `RAIL` (#0F3D2E); status "Simpan" berupa kotak hijau kecil + kata `KEEP_TEXT`.
- **Abu kebiruan = dilindungi.** Status "Dilindungi" (`LOCKED_TEXT`) untuk file sistem yang tidak bisa dihapus; kotak centangnya nonaktif.
- **Merah hanya untuk kegagalan** (`DANGER`), tidak untuk tombol hapus.

## Warna

| Token | Nilai | Dipakai untuk |
|---|---|---|
| `RAIL` | #0F3D2E | Rel navigasi, tombol utama, ID grup |
| `RAIL_ACTIVE` | #1F7A4D | Item navigasi aktif |
| `GROUND` | #F4F5F1 | Latar halaman |
| `SURFACE` | #FFFFFF | Kolom isian, panel |
| `SUNKEN` | #E9ECE7 | Kontrol tersegmentasi, trek meter |
| `HAIRLINE` | #D7DCD6 | Garis pemisah 1 px |
| `TEXT` / `MUTED` / `FAINT` | #1B1F1D / #545C58 / #787F7B | Teks utama, sekunder, tersier |
| `KEEP`, `KEEP_TEXT` | #1F7A4D, #195939 | Simpan |
| `BIN`, `BIN_TEXT`, `BIN_INK` | #E0A100, #6E4E00, #211A06 | Ke Recycle Bin (satu-satunya pemakai kuning) |
| `ROW_HOVER` | #ECEFE9 | Baris disorot |
| `ROW_BIN`, `ROW_BIN_HOVER` | #FCF4D8, #F9EDC4 | Baris yang menuju Recycle Bin |
| `DANGER*` | #B42318, #FDE8E6 | Gagal, error |

Meter pemakaian drive: hijau, berubah merah (`DANGER`, atau `RAIL_WARN` #F28B7A di rel gelap) bila lebih dari 90 % terpakai. Baki pilihan memakai meter kuning karena isinya memang menuju Recycle Bin.

## Tipografi

Font diambil dari `C:\Windows\Fonts` saat aplikasi dibuka (tanpa file font tambahan di paket):

- Segoe UI — teks biasa. Segoe UI Semibold (keluarga `semibold`) — judul, angka statistik, label tag.
- Consolas (`mono`) — path, ID grup (`G-0001`, `S-0001`), tanggal, ukuran di tabel. Path panjang dipotong **di tengah** agar nama file tetap terlihat.
- Segoe Fluent Icons / Segoe MDL2 Assets (`icons`) — ikon. Jika tidak ada, tombol ikon jatuh ke teks.

Skala: judul halaman 22, judul bagian 15, teks 13.5–14, keterangan 12–12.5, tag 11.

## Bentuk dan jarak

Acuannya alat kerja Windows yang sudah dikenal (tampilan Details di Explorer, WizTree, Everything), bukan dashboard.

- Garis 1 px (`HAIRLINE`), sudut 3–4 px, tanpa bayangan kecuali dialog modal dan toast. Tidak ada kartu; tidak ada garis warna di satu sisi kotak.
- Judul halaman 20 px dengan keterangan pendek di baris yang sama. Ringkasan hasil satu baris (`120 file · 126 MB · 60 grup duplikat`), bukan deretan angka besar.
- Tombol berisi teks saja; ikon hanya di rel navigasi dan baris tabel.
- **Tabel hasil:** judul kolom (Status, [Lokasi/Versi], Nama, Folder, Ukuran, Diubah) lalu baris 28 px. Nama file dan folder dipisah; keduanya dipotong di tengah bila terlalu panjang, teks lengkap di tooltip. Ukuran rata kanan. Baris disorot saat kursor lewat; baris yang dicentang berlatar kuning muda. Empat ikon aksi samar, jelas saat baris disorot. Klik ganda nama membuka file (file program: hanya lokasinya). Kolom Folder bisa diklik: bergaris bawah hijau saat disorot, membuka Explorer dengan file terpilih. Nama file gambar menampilkan pratinjau 320 px saat disorot, di semua tab.
- **Judul grup:** ID samar (`G-0001`), nama file tebal, "3 salinan × 2,9 MB", lalu di kanan "hemat 5,7 MB" dan pita skala (`copy_strip`): satu ruas per salinan, panjang sebanding ukuran grup; ruas yang akan dibuang kuning.
- **Pemilih drive:** daftar berbaris (centang, huruf drive, nama, batang pemakaian, sisa ruang, jenis), bukan petak kartu. Seluruh baris bisa diklik.
- Tampilan kosong rata kiri: judul pendek + satu kalimat yang mengajari langkah berikutnya, tanpa ikon besar.

## Komponen (`widgets.rs`)

**Foto mirip:** di atas baris tabel tiap grup ada deretan pratinjau 168×126 (latar `SUNKEN`, garis `HAIRLINE`; garis 2 px kuning bila foto dicentang). Keterangan di bawahnya: "Resolusi terbesar" (hijau) untuk foto pertama, "Mirip N%" untuk lainnya. Sorot untuk pratinjau 320 px dan path lengkap; klik dua kali membuka foto. Thumbnail dimuat dua thread di latar belakang.

`page_header`, `segmented`, `result_tabs` (label + badge jumlah abu), `pager` (bernomor, celah `…`), `empty_state_action`, `skeleton`, `toast` (bingkai penuh, ikon berwarna: hijau selesai, kuning Recycle Bin, merah gagal), `stat_row` (satu baris), `cell`, `cell_text`, `fit_middle`, `row_background`, `status_cell`, `row_icon`, `column_label`, `copy_strip`, `path_label`, `path_input`, `primary`, `secondary`, `bin_button`, `icon_button`, `notice`, `empty_state`, `meter`.

## Perilaku

- Tidak ada aksi yang mengubah file tanpa dialog konfirmasi yang menyebut jumlah file dan ukuran.
- Pemilihan otomatis selalu menyisakan satu salinan; baki menolak jika semua salinan satu grup dicentang.
- Bilah status bawah selalu menampilkan tahap kerja, progres, path yang sedang dibaca, dan tombol Batalkan.
- Toast muncul di pojok kanan bawah area isi, naik 12 px dalam 0,18 dtk, hilang setelah 8 dtk kecuali disorot. Satu toast sekaligus; yang baru menggantikan yang lama.
- Selama pindai, hasil lama disembunyikan dan diganti baris kerangka agar tidak ada aksi pada data usang.
- Bahasa antarmuka: Indonesia, singkat, kata kerja di tombol ("Mulai pindai", "Kirim ke Recycle Bin").
