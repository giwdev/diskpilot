# Changelog

Format mengikuti [Keep a Changelog](https://keepachangelog.com/id-ID/1.1.0/), versi mengikuti [SemVer](https://semver.org/lang/id/).

## [0.2.1] - 2026-12-22

### Diubah
- Lisensi diganti dari MIT ke Apache-2.0, dengan file `NOTICE` berisi pemilik hak cipta dan tautan sumber asli. Fitur aplikasi tidak berubah. Salinan 0.2.0 tetap berlisensi MIT.

## [0.2.0] - 2026-12-21

### Ditambahkan
- Pindai seluruh disk: beberapa drive sekaligus, lengkap dengan sisa ruang. Mode satu folder tetap ada.
- Tab hasil: Duplikat persis, Serupa beda versi, Foto mirip, File terbesar.
- Foto mirip (opsional): foto yang sama walau di-resize, dikompres ulang, atau beda format, dengan pratinjau gambar dan "Sisakan resolusi terbesar". CLI: `scan --photos`.
- Hapus langsung dari hasil: per file atau yang dicentang, selalu ke Recycle Bin. Pilih otomatis "sisakan yang terlama / terbaru / path terpendek / path terpanjang".
- Aksi per baris: buka file, buka lokasi di Explorer, salin path. Klik kolom Folder membuka Explorer dengan file terpilih; nama file gambar menampilkan pratinjau saat disorot.
- Jendela "Lihat rincian" untuk file yang gagal dikirim ke Recycle Bin (dari bilah status atau toast): ringkasan alasan, daftar path, buka lokasi, salin path.
- Progres pindai dengan tombol Batalkan, baris kerangka selama pindai, dan toast saat selesai.
- Filter, urutan, halaman bernomor, ekspor CSV.
- `diskpilot.exe <folder>` (atau seret folder ke exe) langsung memindai folder itu.
- CLI: `scan` menerima beberapa path, `--all-drives`, `--include-system`, `--largest N`.
- Ikon aplikasi dan info versi di exe.
- GitHub Actions untuk tes dan rilis otomatis.

### Keamanan
- Salinan terakhir di setiap grup duplikat tidak pernah dihapus; isi diverifikasi ulang (hash penuh) sebelum salinan lain dipindahkan.
- Folder sistem dilewati secara bawaan dan file di sana tidak bisa dihapus dari aplikasi.
- File cloud yang belum diunduh (OneDrive Files On-Demand) tidak dibaca.
- Setiap pemindahan ke Recycle Bin dicatat di `data\logs\`.

### Diubah
- Tampilan baru: tabel hasil berkolom (Status, Nama, Folder, Ukuran, Diubah), daftar drive berbaris, ringkasan satu baris.
- Nama kamera generik (`IMG_`, `VID_`, `DSC_`, …) tidak lagi dikelompokkan sebagai "nama mirip".

### Diperbaiki
- "Buka lokasi" kini benar-benar memilih file di Explorer (lewat API shell Windows), juga saat Explorer sudah terbuka.
- Alasan gagal dari Windows (misalnya file sedang dipakai, akses ditolak) kini tertulis jelas, bukan kode mentah dengan huruf rusak.
- Penentuan lokasi asal file salah bila nama folder diawali nama folder lain (`D:\Data` vs `D:\Data2`).
- Indeks kehilangan hash lama untuk file yang tidak dihitung ulang, dan menghapus entri file yang hanya tidak ikut ditelusuri.
- Undo perapian bisa dijalankan ulang pada catatan yang sama.

## [0.1.0]

Rilis awal: pindai duplikat dan file serupa, bandingkan lokasi, daftar aplikasi, bersihkan temp/cache, rapikan folder dengan undo.
