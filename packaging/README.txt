diskpilot - aplikasi portable (versi GUI)
=========================================

Tidak perlu instalasi. Salin folder ini ke mana saja, termasuk ke flashdisk.
Klik dua kali diskpilot.exe untuk membuka jendela aplikasi.
Seret sebuah folder ke diskpilot.exe (atau: diskpilot.exe "D:\Folder") untuk
langsung memindai folder itu.

Menu di jendela aplikasi
------------------------
- Pindai      : "Seluruh disk" (pilih drive) atau "Satu folder". Hasil dibagi
                tab: Duplikat persis, Serupa (beda versi), Foto mirip, File
                terbesar. "Foto mirip" muncul bila "Cari foto mirip" dicentang:
                foto yang sama walau sudah di-resize atau dikompres ulang
                (misalnya dari WhatsApp), lengkap dengan pratinjau gambar.
                Centang manual atau pakai "Pilih otomatis: sisakan yang terlama/
                terbaru/path terpendek", lalu "Kirim ke Recycle Bin".
                Tiap baris punya tombol buka file, buka lokasi di Explorer,
                salin path, dan kirim satu file ke Recycle Bin. Ekspor CSV ada.
- Bandingkan  : cari file sama atau serupa di dua drive/folder.
- Aplikasi    : daftar aplikasi terpasang (Registry) yang sama atau serupa.
- Bersihkan   : pratinjau temp dan cache browser, lalu kirim yang dipilih ke
                Recycle Bin.
- Rapikan     : pindahkan file ke subfolder per jenis + tombol Undo.

Pengaman
--------
- File hanya dikirim ke Recycle Bin, tidak pernah dihapus permanen.
- Minimal satu salinan di tiap grup duplikat selalu disisakan, dan isinya
  dicek ulang (hash penuh) sebelum salinan lain dipindahkan.
- Folder sistem (Windows, Program Files, ProgramData, $Recycle.Bin, dll.)
  dilewati secara bawaan. Bisa ikut dipindai, tapi file di sana tidak bisa
  dihapus dari aplikasi.
- File OneDrive/cloud yang belum diunduh tidak dibaca (tidak memicu unduhan).
- Pindai bisa dibatalkan kapan saja lewat tombol "Batalkan" di bilah bawah.

Data
----
Indeks scan dan catatan undo/hapus disimpan di folder "data" di samping
diskpilot.exe. Jika folder itu tidak bisa ditulis, data disimpan di
%LOCALAPPDATA%\diskpilot. Folder data boleh dihapus kapan saja; pindai
berikutnya hanya akan lebih lambat.

Versi baris perintah (opsional)
-------------------------------
  diskpilot-cli.exe scan D:\ E:\Foto
  diskpilot-cli.exe scan E:\Foto --photos
  diskpilot-cli.exe scan --all-drives --min-size 1048576 --largest 200
  diskpilot-cli.exe scan C:\ --include-system
  diskpilot-cli.exe compare E:\ G:\ --fast --min-size 1048576
  diskpilot-cli.exe apps
  diskpilot-cli.exe clean
  diskpilot-cli.exe tidy "%USERPROFILE%\Downloads"
  diskpilot-cli.exe undo
Tambahkan --json untuk keluaran JSON. Temp Windows dan cache Windows Update
butuh hak admin (Run as administrator).

LISENSI
-------
Copyright 2026 giwdev. Apache License 2.0, lihat LICENSE dan NOTICE.
Sumber: https://github.com/giwdev/diskpilot
